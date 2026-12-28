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
    "nodeValue",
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

pub fn install_reflected_accessors_value(value: &JsValue, names: &[&str]) {
    if let JsValue::Object(obj) = value {
        install_reflected_accessors(&mut obj.borrow_mut(), names);
    }
}

fn install_reflected_accessors(obj: &mut JsObject, names: &[&str]) {
    for name in names {
        obj.properties.insert(
            String::from(*name),
            Property::accessor(
                Some(accessor_fn(name, false, el_reflected_property_get)),
                Some(accessor_fn(name, true, el_reflected_property_set)),
            ),
        );
    }
}

pub(super) fn reflected_storage_name(name: &str) -> String {
    let mut stored = String::from("__dom_prop_");
    stored.push_str(name);
    stored
}

fn reflected_attribute_name(name: &str) -> &str {
    match name {
        "className" => "class",
        "httpEquiv" => "http-equiv",
        "srcSet" => "srcset",
        "fetchPriority" => "fetchpriority",
        _ => name,
    }
}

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
            3 => {
                let live = get_bridge(vm)
                    .and_then(|b| b.element_wrappers.get(&id))
                    .map(|node| node.get_property("__dom_prop_textContent"));
                if let Some(JsValue::String(value)) = live {
                    text.push_str(&value);
                } else {
                    text.push_str(&read_text_content(vm, id));
                }
            }
            _ => {}
        }
    }
    text
}

fn el_reflected_property_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    reflected_get(vm, vm.current_property_name.clone().into())
}

fn reflected_get(vm: &mut Vm, name: String) -> JsValue {
    if name == "placeholder" {
        return match super::live_attribute(vm, this_node_id(vm), "placeholder") {
            JsValue::String(text) => JsValue::String(text),
            _ => JsValue::String(String::new().into()),
        };
    }
    if name == "dir" {
        // Reflect the enumerated attribute, not the inherited CSS direction.
        let raw = el_get_attribute(vm, &[JsValue::String(name.into())]);
        if let JsValue::String(value) = raw {
            let lower = value.to_ascii_lowercase();
            if matches!(lower.as_str(), "ltr" | "rtl" | "auto") {
                return JsValue::String(lower.into());
            }
        }
        return JsValue::String(String::new().into());
    }
    if matches!(name.as_str(), "loop" | "checked" | "disabled") {
        return el_has_attribute(vm, &[JsValue::String(name.into())]);
    }
    if name == "async" {
        if vm.current_this.get_property("__forceAsync").to_boolean() {
            return JsValue::Bool(true);
        }
        return el_has_attribute(vm, &[JsValue::String(name.into())]);
    }
    if name == "noModule" {
        return el_has_attribute(vm, &[JsValue::String("nomodule".into())]);
    }
    if name == "innerText" && vm.current_this.get_property("nodeType").to_number() == 1.0 {
        let text = match inner_text::rendered(vm) {
            Some(text) => text,
            None => live_descendant_text(vm, &vm.current_this.clone()),
        };
        return JsValue::String(text.into());
    }
    let is_script_text = name == "text" && read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("script");
    if is_script_text
        || name == "textContent" && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 1 | 11)
    {
        return JsValue::String(live_descendant_text(vm, &vm.current_this.clone()).into());
    }
    if name == "innerHTML" || name == "outerHTML" {
        if let Some(html) = markup::live_html(vm, name == "outerHTML") {
            return JsValue::String(html.into());
        }
        // The committed document is current, unlike a value assigned earlier.
        let id = this_node_id(vm);
        let settled = get_bridge(vm).is_some_and(|b| b.mutations.is_empty() && b.resolve_node_id(id).is_some());
        if settled && !read_tag_name(vm, id).eq_ignore_ascii_case("template") {
            return JsValue::String(if name == "innerHTML" {
                read_inner_html(vm, id)
            } else {
                crate::js::read_outer_html(vm, id)
            }.into());
        }
    }
    let stored = if matches!(name.as_str(), "data" | "nodeValue" | "innerText")
        && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 3 | 8)
    {
        vm.current_this.get_property("__dom_prop_textContent")
    } else {
        vm.current_this.get_property(&reflected_storage_name(&name))
    };
    if name == "src" {
        // URL attributes preserve the literal spelling for getAttribute,
        // while the IDL property resolves against the document.
        let raw = if stored.is_undefined() {
            super::live_attribute(vm, this_node_id(vm), "src")
        } else {
            stored
        };
        return match raw {
            JsValue::String(value) => JsValue::String(super::window::reflect_url(vm, &value).into()),
            _ => JsValue::String(String::new().into()),
        };
    }
    if name == "href" {
        let id = this_node_id(vm);
        let raw = if stored.is_undefined() { super::live_attribute(vm, id, "href") } else { stored };
        return match raw {
            JsValue::Undefined | JsValue::Null => JsValue::String(String::new().into()),
            value => JsValue::String(super::window::reflect_url(vm, &value.to_js_string()).into()),
        };
    }
    if !stored.is_undefined() {
        return stored;
    }

    match name.as_str() {
        "textContent" | "innerText" | "nodeValue" | "data" | "text" => {
            JsValue::String(read_text_content(vm, this_node_id(vm)).into())
        }
        // The raw value of a text area starts as its text (HTML 4.10.11).
        "value" if super::read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("textarea") => {
            match super::live_attribute(vm, this_node_id(vm), "value") {
                JsValue::String(typed) => JsValue::String(typed),
                _ => JsValue::String(live_descendant_text(vm, &vm.current_this.clone()).into()),
            }
        }
        "type" if super::read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("button") => {
            let kind = match super::live_attribute(vm, this_node_id(vm), "type") {
                JsValue::String(kind) => kind.to_ascii_lowercase(),
                _ => String::new(),
            };
            JsValue::String(if matches!(kind.as_str(), "button" | "reset") { kind } else { "submit".into() }.into())
        }
        // Mode "default/on" (HTML 4.10.5.4).
        "value" if choice::control_kind(vm).is_some_and(|kind| matches!(kind.to_js_string().as_str(), "checkbox" | "radio")) => {
            match super::live_attribute(vm, this_node_id(vm), "value") {
                JsValue::String(value) => JsValue::String(value),
                _ => JsValue::String("on".into()),
            }
        }
        "type" if choice::control_kind(vm).is_some() => choice::control_kind(vm).unwrap_or(JsValue::Undefined),
        "innerHTML" => JsValue::String(read_inner_html(vm, this_node_id(vm)).into()),
        "outerHTML" => JsValue::String(crate::js::read_outer_html(vm, this_node_id(vm)).into()),
        "contentWindow" => vm.get_global("window"),
        "contentDocument" => vm.get_global("document"),
        _ => match super::live_attribute(vm, this_node_id(vm), reflected_attribute_name(&name)) {
            JsValue::String(s) => JsValue::String(s),
            _ => JsValue::String(String::new().into()),
        },
    }
}

fn el_reflected_property_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    reflected_set(vm, args, vm.current_property_name.clone().into())
}

/// What `getAttribute("value")` answers once an input has a value of its own
/// (its "dirty value"). The attribute in the tree then holds the shown text.
pub(super) const DEFAULT_VALUE: &str = "__defaultValue";

/// Separate the value of an input from its attribute. `default` is the
/// attribute as it was.
pub(super) fn detach_value(control: &JsValue, default: JsValue) {
    if control.get_property(DEFAULT_VALUE).is_undefined() {
        control.set_hidden_property(DEFAULT_VALUE.into(), default);
    }
}

/// Inputs whose value is not just another name for the attribute.
fn has_own_value(vm: &mut Vm, id: i64) -> bool {
    if !read_tag_name(vm, id).eq_ignore_ascii_case("input") {
        return false;
    }
    !matches!(super::live_attribute(vm, id, "type"), JsValue::String(kind)
        if ["hidden", "submit", "image", "reset", "button", "checkbox", "radio"].iter().any(|k| kind.eq_ignore_ascii_case(k)))
}

/// Properties whose only state is the content attribute.
fn is_attribute_only(name: &str) -> bool {
    matches!(name, "id" | "dir" | "placeholder" | "src" | "srcdoc" | "href" | "name" | "type"
        | "alt" | "target" | "rel" | "title" | "lang" | "content" | "httpEquiv" | "download")
}

pub(super) fn reflected_set(vm: &mut Vm, args: &[JsValue], mut name: String) -> JsValue {
    if name == "text" && read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("script") {
        name = "textContent".into();
    }
    let mut value = args.first().cloned().unwrap_or(JsValue::Undefined);
    if matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))
        && !matches!(name.as_str(), "noModule" | "async" | "loop" | "checked" | "disabled" | "contentWindow" | "contentDocument")
    {
        let Some(text) = vm.string_of(&value) else { return JsValue::Undefined };
        value = JsValue::String(text.into());
    }
    if matches!(name.as_str(), "noModule" | "async" | "loop" | "checked" | "disabled") {
        if name == "async" {
            vm.current_this.delete_property("__forceAsync");
        }
        let attr = JsValue::String(name.to_ascii_lowercase().into());
        return if value.to_boolean() {
            if name == "checked" {
                choice::release_group(vm);
            }
            el_set_attribute(vm, &[attr, JsValue::String(String::new().into())])
        } else {
            el_remove_attribute(vm, &[attr])
        };
    }
    if name == "className" {
        return el_set_attribute(vm, &[JsValue::String("class".into()), value]);
    }
    if is_attribute_only(&name) {
        let attribute = JsValue::String(reflected_attribute_name(&name).into());
        return el_set_attribute(vm, &[attribute, value]);
    }
    if matches!(name.as_str(), "data" | "nodeValue" | "textContent" | "innerText")
        && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 3 | 8)
    {
        // CharacterData has one backing string, including before insertion.
        let text = match value {
            JsValue::Null | JsValue::Undefined if name != "data" => String::new(),
            _ => value.to_js_string(),
        };
        let node_id = this_node_id(vm);
        super::mutation_observer::text(vm, node_id);
        vm.current_this.set_property("length".into(), JsValue::Number(text.encode_utf16().count() as f64));
        vm.current_this.set_hidden_property("__dom_prop_textContent".into(), JsValue::String(text.clone().into()));
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(DomMutation::SetTextContent { node_id, text });
        }
        return JsValue::Undefined;
    }
    if matches!(name.as_str(), "textContent" | "innerText")
        && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 1 | 11)
    {
        // Use the very same Text wrapper for immediate script access and for
        // commit. A string-only mutation would create an unrelated DOM node.
        let parent = vm.current_this.clone();
        let text = match value {
            JsValue::Null | JsValue::Undefined => String::new(),
            _ => value.to_js_string(),
        };
        let mut children = Vec::new();
        if name == "innerText" {
            children = inner_text::nodes(vm, &text);
        } else if !text.is_empty() {
            children.push(super::document::doc_create_text_node(vm, &[JsValue::String(text.into())]));
        }
        if parent.get_property("__nodeId").is_undefined() {
            js_replace_children(vm, &parent, &children);
            return JsValue::Undefined;
        }
        return el_replace_children(vm, &children);
    }
    let nid = this_node_id(vm);
    if name == "value" && has_own_value(vm, nid) {
        let default = super::live_attribute(vm, nid, "value");
        detach_value(&vm.current_this, default);
    }
    vm.current_this
        .set_hidden_property(reflected_storage_name(&name), value.clone());

    if name == "text" {
        prepare_filled_script(vm, &vm.current_this.clone());
    }
    if name == "innerHTML" {
        let tag = read_tag_name(vm, nid);
        if tag.eq_ignore_ascii_case("template") {
            let fragment = components::parse_template(vm, &value.to_js_string());
            fragment.set_hidden_property(components::INERT.into(), JsValue::Bool(true));
            mark_template_scripts(vm, &fragment);
            vm.current_this.set_property("content".into(), fragment);
            return JsValue::Undefined;
        }
        // Document queries and child collections must see the replacement
        // during this JS turn. Commit the same nodes that those queries return.
        if matches!(tag.as_str(), "SCRIPT" | "STYLE") {
            // Their markup is plain text, the same as `textContent`.
            vm.current_this.delete_property(&reflected_storage_name(&name));
            return reflected_set(vm, &[JsValue::String(value.to_js_string().into())], "textContent".into());
        }
        if matches!(tag.as_str(), "TITLE" | "TEXTAREA") {
            // Only character references count. Pages decode them this way.
            vm.current_this.delete_property(&reflected_storage_name(&name));
            let text = crate::html::decode_text(&value.to_js_string());
            return reflected_set(vm, &[JsValue::String(text.into())], "textContent".into());
        }
        let context = crate::dom::Tag::from_str(&tag.to_ascii_lowercase());
        let nodes = components::parse_nodes(vm, &value.to_js_string(), context);
        return el_replace_children(vm, &nodes);
    }
    if name == "outerHTML" {
        // The parsed nodes take the place of the element right away.
        let parent = live_parent(vm, &vm.current_this.clone());
        let context = crate::dom::Tag::from_str(&read_tag_name(vm, extract_node_id(&parent)).to_ascii_lowercase());
        let fragment = components::parse_within(vm, &value.to_js_string(), context);
        return insert_siblings(vm, &[fragment], false, true);
    }
    if let Some(bridge) = get_bridge(vm) {
        match name.as_str() {
            "textContent" | "innerText" | "nodeValue" | "data" | "text" => {
                bridge.mutations.push(DomMutation::SetTextContent {
                    node_id: nid,
                    text: value.to_js_string(),
                });
            }
            "innerHTML" => {
                bridge.mutations.push(DomMutation::SetInnerHTML {
                    node_id: nid,
                    html: value.to_js_string(),
                });
            }
            "contentWindow" | "contentDocument" => {}
            _ => {
                let attribute = reflected_attribute_name(&name);
                let old = super::live_attribute(vm, nid, attribute);
                super::mutation_observer::attribute(vm, &vm.current_this.clone(), attribute, &old);
                if let Some(bridge) = get_bridge(vm) {
                    queue_attribute(bridge, nid, attribute.into(), value.to_js_string());
                }
            }
        }
    }
    JsValue::Undefined
}

pub fn install_event_handler_accessors_value(value: &JsValue) {
    if let JsValue::Object(obj) = value {
        install_event_handler_accessors(&mut obj.borrow_mut());
    }
}

fn install_event_handler_accessors(obj: &mut JsObject) {
    for name in super::handlers::GLOBAL.iter().chain(super::handlers::NODES) {
        obj.properties.insert(
            String::from(*name),
            Property::accessor(
                Some(accessor_fn(name, false, el_event_handler_get)),
                Some(accessor_fn(name, true, el_event_handler_set)),
            ),
        );
    }
}

fn event_handler_storage_name(name: &str) -> String {
    let mut stored = String::from("__event_handler_");
    stored.push_str(name);
    stored
}

fn el_event_handler_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let value = vm
        .current_this
        .get_property(&event_handler_storage_name(&name));
    if value.is_undefined() {
        let element = vm.current_this.clone();
        super::handler_attributes::compiled(vm, &element, &name)
    } else {
        value
    }
}

fn el_event_handler_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let callback = args.first().cloned().unwrap_or(JsValue::Null);
    vm.current_this
        .set_hidden_property(event_handler_storage_name(&name), callback.clone());

    let node_id=if vm.current_this.get_property("nodeType").to_number()==9.0 {0}
        else {super::event_listener_node_key(this_node_id(vm))};
    let event=String::from(name.strip_prefix("on").unwrap_or(&name));
    if let Some(bridge)=get_bridge(vm) {
        let old: Vec<_> = bridge.listeners_of(node_id)
            .filter(|l| l.inline && l.event == event)
            .map(|l| l.registration).collect();
        for registration in old {
            bridge.remove_listener(registration);
        }
        if matches!(callback, JsValue::Function(_) | JsValue::Object(_)) {
            bridge.event_listeners.push(super::EventListener {
                node_id, event, callback, inline: true, capture: false,
                once: false, registration: super::next_registration(),
            });
        }
    }
    JsValue::Undefined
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

// Keep qualified names in the DOM so SVG serialization sees xlink:href.
// Namespace methods match by URI and local name, including pending writes.
fn attr_namespace(vm: &mut Vm, args: &[JsValue]) -> String {
    match args.first() {
        None | Some(JsValue::Null | JsValue::Undefined) => String::new(),
        Some(_) => arg_string(vm, args, 0),
    }
}

fn lookup_attribute_ns(vm: &mut Vm, ns: &str, local: &str) -> Option<(String, String)> {
    let node = this_node_id(vm);
    let attrs = node_attributes(vm, node);
    attrs.into_iter().find(|(name, _)| {
        let (prefix, suffix) = name.split_once(':').unwrap_or(("", name));
        if local != suffix {
            return false;
        }
        let key = alloc::format!("\0attr-ns:{}", name);
        if let JsValue::String(uri) = vm.current_this.get_property(&key) {
            return ns == uri;
        }
        match prefix {
            "xlink" => ns == "http://www.w3.org/1999/xlink",
            "xml" => ns == "http://www.w3.org/XML/1998/namespace",
            "xmlns" => ns == "http://www.w3.org/2000/xmlns/",
            "" if name == "xmlns" => ns == "http://www.w3.org/2000/xmlns/",
            "" => ns.is_empty(),
            _ => false,
        }
    })
}

fn el_get_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let namespace = attr_namespace(vm, args);
    let argument = arg_string(vm, args, 1);
    lookup_attribute_ns(vm, &namespace, &argument)
        .map_or(JsValue::Null, |(_, value)| JsValue::String(value.into()))
}

fn el_has_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(!el_get_attribute_ns(vm, args).is_null())
}

fn el_remove_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let namespace = attr_namespace(vm, args);
    let argument = arg_string(vm, args, 1);
    if let Some((name, _)) = lookup_attribute_ns(vm, &namespace, &argument) {
        vm.current_this.set_hidden_property(alloc::format!("\0attr-ns:{}", name), JsValue::Undefined);
        el_remove_attribute(vm, &[JsValue::String(name.into())]);
    }
    JsValue::Undefined
}

fn el_set_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ns = attr_namespace(vm, args);
    let name = arg_string(vm, args, 1);
    let value = arg_string(vm, args, 2);
    if !ns.is_empty() {
        let local = name.rsplit(':').next().unwrap_or(&name);
        if let Some((old, _)) = lookup_attribute_ns(vm, &ns, local) {
            if old != name {
                el_remove_attribute(vm, &[JsValue::String(old.into())]);
            }
        }
    }
    vm.current_this.set_hidden_property(alloc::format!("\0attr-ns:{}", name), JsValue::String(ns.into()));
    el_set_attribute(vm, &[JsValue::String(name.into()), JsValue::String(value.into())])
}

pub(super) fn hidden_get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    match el_get_attribute(vm, &[JsValue::String("hidden".into())]) {
        JsValue::Null => JsValue::Bool(false),
        JsValue::String(s) if s.eq_ignore_ascii_case("until-found") =>
            JsValue::String("until-found".into()),
        _ => JsValue::Bool(true),
    }
}

pub(super) fn hidden_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = JsValue::String("hidden".into());
    let Some(value) = args.first().filter(|v| v.to_boolean()) else {
        return el_remove_attribute(vm, &[name]);
    };
    let attr = if matches!(value, JsValue::String(s) if s.eq_ignore_ascii_case("until-found")) {
        "until-found"
    } else {
        ""
    };
    el_set_attribute(vm, &[name, JsValue::String(attr.into())])
}

/// Elements of HTML know their attributes in lower case (DOM, 4.9). Others,
/// such as those of SVG, keep names like `viewBox`.
fn attribute_name(vm: &Vm, mut name: String) -> String {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        let html = match vm.current_this.get_property("namespaceURI") {
            JsValue::String(space) => space.as_str() == "http://www.w3.org/1999/xhtml",
            _ => true,
        };
        if html {
            name.make_ascii_lowercase();
        }
    }
    name
}

pub(super) fn el_get_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let name = arg_string(vm, args, 0);
    let name = attribute_name(vm, name);
    if name.eq_ignore_ascii_case("dir") {
        let pending = vm.current_this.get_property("__dirAttribute");
        if !pending.is_undefined() {
            return pending;
        }
        return super::live_attribute(vm, nid, "dir");
    }
    if name.eq_ignore_ascii_case("hidden") {
        let pending = vm.current_this.get_property("__hiddenAttribute");
        if !pending.is_undefined() { return pending; }
        return super::live_attribute(vm, nid, "hidden");
    }
    if name.eq_ignore_ascii_case("id") {
        let pending = vm.current_this.get_property("__idAttribute");
        if !pending.is_undefined() { return pending; }
    }
    if name.eq_ignore_ascii_case("class") {
        let pending = vm.current_this.get_property("__classAttribute");
        if !pending.is_undefined() {return pending;}
    }
    if name.eq_ignore_ascii_case("nomodule") {
        let pending = vm.current_this.get_property("__noModuleAttribute");
        if !pending.is_undefined() { return pending; }
        return super::live_attribute(vm, nid, "nomodule");
    }
    if name.eq_ignore_ascii_case("value") {
        let default = vm.current_this.get_property(DEFAULT_VALUE);
        if !default.is_undefined() { return default; }
    }
    super::live_attribute(vm, nid, &name)
}

// Keep the same DOMTokenList object when script writes className or class.
// Both must reflect the change synchronously, before the next DOM commit.
pub(super) fn cache_class(element: &JsValue, value: &JsValue) {
    let class = if value.is_null() { JsValue::String(String::new().into()) } else { value.clone() };
    element.set_hidden_property("__classAttribute".into(), value.clone());
    element.set_hidden_property(reflected_storage_name("className"), class.clone());
    element.get_property(CLASS_LIST).set_property("__value".into(), class);
}

// Keep id, getAttribute and hasAttribute coherent between layout commits.
// The IDL getter returns the empty string for a missing ID, the content
// attribute itself must still be absent.
fn cache_id(element: &JsValue, value: JsValue) {
    let id = if value.is_null() { JsValue::String(String::new().into()) } else { value.clone() };
    element.set_hidden_property("__idAttribute".into(), value);
    element.set_hidden_property(reflected_storage_name("id"), id);
}

// Keep the virtual selector tree in sync for both reflected properties and
// setAttribute before the UI thread receives the mutation batch.
pub(super) fn queue_attribute(bridge: &mut super::DomBridge, nid: i64, name: String, value: String) {
    if let Some(node) = bridge.get_virtual_mut(nid) {
        if let Some(attr) = node.attrs.iter_mut().find(|(k, _)| k == &name) {
            attr.1 = value.clone();
        } else {
            node.attrs.push((name.clone(), value.clone()));
        }
    }
    bridge.mutations.push(DomMutation::SetAttribute { node_id: nid, name, value });
}

pub(super) fn el_set_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let mut name = arg_string(vm, args, 0);
    if vm.pending_exception.is_some() || super::names::refused(vm, &name, super::names::attribute(&name)) {
        return JsValue::Undefined;
    }
    name = attribute_name(vm, name);
    let old = super::live_attribute(vm,nid,&name);
    let value = arg_string(vm, args, 1);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if name.eq_ignore_ascii_case("value") {
        let default = vm.current_this.get_property(DEFAULT_VALUE);
        if !default.is_undefined() {
            // The input keeps the text that was entered or assigned.
            let text = JsValue::String(value.into());
            super::mutation_observer::attribute(vm, &vm.current_this.clone(), "value", &default);
            vm.current_this.set_hidden_property(DEFAULT_VALUE.into(), text.clone());
            refresh_attribute_map(vm, &vm.current_this.clone());
            components::attribute_changed(vm, &name, default, text);
            return JsValue::Undefined;
        }
    }
    super::mutation_observer::attribute(vm, &vm.current_this.clone(), if name == "className" { "class" } else { &name }, &old);
    if name.eq_ignore_ascii_case("src") {
        super::media::source::attach(vm, &value);
    }
    update_dataset(&vm.current_this, &name, Some(&value));
    if name == "className" {
        name = String::from("class");
    }
    #[cfg(feature = "host")]
    if libjs::debug_flag!("SURF_DEBUG_CLASS_MUTATIONS")
        && name.eq_ignore_ascii_case("class")
    {
        eprintln!(
            "[js-dom-debug] setAttribute class nid={} value={}",
            nid, value
        );
    }

    if name.eq_ignore_ascii_case("id") {
        name.make_ascii_lowercase();
        cache_id(&vm.current_this, JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("dir") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__dirAttribute".into(), JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("hidden") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__hiddenAttribute".into(), JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("nomodule") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__noModuleAttribute".into(), JsValue::String(value.clone().into()));
    }

    if name.eq_ignore_ascii_case("async") {
        name.make_ascii_lowercase();
        // Adding the attribute clears force-async. Removing an absent
        // attribute alone must not change a new script's default.
        vm.current_this.delete_property("__forceAsync");
    }
    // Update virtual node if applicable.
    if let Some(bridge) = get_bridge(vm) {
        queue_attribute(bridge, nid, name.clone(), value.clone());
    }

    // Update cached properties on `this`.
    if name.eq_ignore_ascii_case("style") {
        inline_style::refresh(&vm.current_this, &value);
    }
    if name.eq_ignore_ascii_case("class") {
        cache_class(&vm.current_this, &JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("value") {
        // Never an own property: it would hide what a user or an embedding
        // page enters later.
        let stored = reflected_storage_name("value");
        if !vm.current_this.get_property(&stored).is_undefined() {
            vm.current_this.set_hidden_property(stored, JsValue::String(value.clone().into()));
        }
    }
    if (name.eq_ignore_ascii_case("src") || name.eq_ignore_ascii_case("srcdoc"))
        && read_tag_name(vm, nid).eq_ignore_ascii_case("iframe")
    {
        let frame = vm.current_this.clone();
        if name.eq_ignore_ascii_case("src") {
            frame.set_hidden_property(String::from("_src"), JsValue::String(value.clone().into()));
        } else {
            frame.set_hidden_property(String::from("_srcdoc"), JsValue::String(value.clone().into()));
        }
        ensure_iframe_browsing_context(vm, &frame);
        iframe_queue_load_event(vm, frame);
    }
    if name.eq_ignore_ascii_case("src") {
        prepare_connected_script(vm);
    }
    refresh_attribute_map(vm, &vm.current_this.clone());
    components::attribute_changed(vm,&name,old,JsValue::String(value.into()));
    JsValue::Undefined
}

fn el_set_attribute_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let attr = args.first().cloned().unwrap_or(JsValue::Undefined);
    let mut name = attr.get_property("name").to_js_string();
    if name.is_empty() {
        name = attr.get_property("nodeName").to_js_string();
    }
    if name.is_empty() {
        return JsValue::Null;
    }
    let value = attr.get_property("value").to_js_string();
    let old = el_attribute_node(vm, &[JsValue::String(name.clone().into())]);
    el_set_attribute(vm, &[JsValue::String(name.into()), JsValue::String(value.into())]);
    old
}

// ═══════════════════════════════════════════════════════════
// Same-origin iframe shim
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

fn install_iframe_shim(vm: &mut Vm, obj: &mut JsObject, src: &str, srcdoc: &str) {
    let (document, window) = make_synthetic_iframe_context(vm, srcdoc);
    obj.set_hidden(String::from("_src"), JsValue::String(String::from(src).into()));
    obj.set_hidden(
        String::from("_srcdoc"),
        JsValue::String(String::from(srcdoc).into()),
    );
    obj.properties
        .insert(String::from("contentDocument"), Property::data(document));
    obj.properties
        .insert(String::from("contentWindow"), Property::data(window));
    obj.properties.insert(
        String::from("src"),
        Property::accessor(
            Some(native_fn("get src", iframe_src_get)),
            Some(native_fn("set src", iframe_src_set)),
        ),
    );
    obj.properties.insert(
        String::from("srcdoc"),
        Property::accessor(
            Some(native_fn("get srcdoc", iframe_srcdoc_get)),
            Some(native_fn("set srcdoc", iframe_srcdoc_set)),
        ),
    );
}

fn iframe_src_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    vm.current_this.get_property("_src")
}

fn iframe_src_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = arg_string(vm, args, 0);
    let frame = vm.current_this.clone();
    if option_env!("SURF_TRACE_FRAMES").is_some() {
        anyos_std::println!("[js-frame] source changed");
    }
    let nid = this_node_id(vm);
    let old = super::live_attribute(vm, nid, "src");
    super::mutation_observer::attribute(vm, &frame, "src", &old);
    frame.set_hidden_property(String::from("_src"), JsValue::String(value.clone().into()));

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetAttribute {
            node_id: nid,
            name: String::from("src"),
            value,
        });
    }

    ensure_iframe_browsing_context(vm, &frame);
    iframe_queue_load_event(vm, frame);
    JsValue::Undefined
}

fn iframe_srcdoc_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    vm.current_this.get_property("_srcdoc")
}

fn iframe_srcdoc_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = arg_string(vm, args, 0);
    let frame = vm.current_this.clone();
    let nid = this_node_id(vm);
    let old = super::live_attribute(vm, nid, "srcdoc");
    super::mutation_observer::attribute(vm, &frame, "srcdoc", &old);
    frame.set_hidden_property(String::from("_srcdoc"), JsValue::String(value.clone().into()));

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetAttribute {
            node_id: nid,
            name: String::from("srcdoc"),
            value,
        });
    }

    ensure_iframe_browsing_context(vm, &frame);
    iframe_queue_load_event(vm, frame);
    JsValue::Undefined
}

fn ensure_iframe_browsing_context(vm: &mut Vm, frame: &JsValue) {
    let srcdoc = frame.get_property("_srcdoc").to_js_string();
    let (document, window) = make_synthetic_iframe_context(vm, &srcdoc);
    frame.set_property(String::from("contentDocument"), document);
    frame.set_property(String::from("contentWindow"), window);
}

fn iframe_queue_load_event(vm: &mut Vm, frame: JsValue) {
    let source = frame.get_property("_src").to_js_string();
    if !source.is_empty() && !source.starts_with("about:blank") && frame.get_property("_srcdoc").to_js_string().is_empty() {
        // The network callback queues load after attaching the child.
        return;
    }
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback: native_fn("__iframe_load_event", iframe_load_event_timer),
                args: alloc::vec![frame.get_property("contentDocument")],
                this_arg: frame,
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            },
        );
    } else {
        iframe_fire_load_event(vm, frame);
    }
}

fn iframe_load_event_timer(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.first().is_some_and(|doc| !vm.current_this.get_property("contentDocument").strict_eq(doc)) {
        return JsValue::Undefined;
    }
    if let Some(JsValue::String(src)) = args.get(1) {
        let id = extract_node_id(&vm.current_this);
        if id < 0 || !get_bridge(vm).is_some_and(|b| live_frame::valid_frame_target(b.dom(), id as usize, src)) {
            return JsValue::Undefined;
        }
    }
    iframe_fire_load_event(vm, vm.current_this.clone());
    JsValue::Undefined
}

fn iframe_fire_load_event(vm: &mut Vm, frame: JsValue) {
    let node_id = extract_node_id(&frame);
    if matches!(frame, JsValue::Undefined | JsValue::Null) {
        return;
    }
    let listener_node_id = super::event_listener_node_key(node_id);
    let saved_this = vm.current_this.clone();
    vm.current_this = frame.clone();
    let evt = super::build_event_object(vm, "load", &super::EventData::None, frame, false, false);
    dispatch_synthetic_event(vm, listener_node_id, "load", Some(evt));
    vm.current_this = saved_this;
    vm.drain_microtasks();
}

fn make_synthetic_iframe_context(vm: &mut Vm, srcdoc: &str) -> (JsValue, JsValue) {
    let document = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
    let window = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));

    document.set_property(String::from("nodeType"), JsValue::Number(9.0));
    document.set_property(
        String::from("nodeName"),
        JsValue::String(String::from("#document").into()),
    );
    frame_dom::populate(vm, &document, srcdoc);
    document.set_property(String::from("defaultView"), window.clone());
    document.set_property(
        String::from("querySelector"),
        native_fn("querySelector", frame_dom::query_selector),
    );
    document.set_property(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", frame_dom::query_selector_all),
    );
    document.set_property(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", frame_dom::get_elements_by_tag_name),
    );
    document.set_property(
        String::from("getElementById"),
        native_fn("getElementById", frame_dom::get_element_by_id),
    );
    document.set_property(
        String::from("createElement"),
        native_fn("createElement", iframe_doc_create_element),
    );
    document.set_property(
        String::from("createElementNS"),
        native_fn("createElementNS", iframe_doc_create_element_ns),
    );
    document.set_property(
        String::from("createTextNode"),
        native_fn("createTextNode", iframe_doc_create_text_node),
    );
    document.set_property(
        String::from("createDocumentFragment"),
        native_fn(
            "createDocumentFragment",
            iframe_doc_create_document_fragment,
        ),
    );
    document.set_property(
        String::from("importNode"),
        native_fn("importNode", iframe_doc_import_node),
    );
    document.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", frame_dom::add_listener),
    );
    document.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", frame_dom::remove_listener),
    );
    document.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", frame_dom::dispatch),
    );

    let base = super::window::frame_window_prototype(vm);
    if let (JsValue::Object(window), JsValue::Object(base)) = (&window, base) {
        window.borrow_mut().prototype = Some(base);
    }
    window.set_hidden_property("globalThis".into(), window.clone());
    window.set_property(String::from("document"), document.clone());
    window.set_property(String::from("self"), window.clone());
    window.set_property(String::from("window"), window.clone());
    window.set_property(String::from("top"), vm.get_global("window"));
    window.set_property(String::from("parent"), vm.get_global("window"));
    window.set_property(String::from("screenX"), JsValue::Number(0.0));
    window.set_property(String::from("screenY"), JsValue::Number(0.0));
    window.set_property(String::from("innerWidth"), JsValue::Number(1024.0));
    window.set_property(String::from("innerHeight"), JsValue::Number(768.0));
    window.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", frame_dom::add_listener),
    );
    window.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", frame_dom::remove_listener),
    );
    window.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", frame_dom::dispatch),
    );
    window.set_property(
        String::from("getComputedStyle"),
        native_fn("getComputedStyle", iframe_get_computed_style),
    );
    // Nobody listens in the initial document yet.
    window.set_property("postMessage".into(), native_fn("postMessage", |_, _| JsValue::Undefined));
    for key in [
        "Event",
        "MouseEvent",
        "KeyboardEvent",
        "WheelEvent",
        "PointerEvent",
        "FocusEvent",
        "InputEvent",
        "CustomEvent",
        "requestAnimationFrame",
        "cancelAnimationFrame",
        "setTimeout",
        "clearTimeout",
        "setInterval",
        "clearInterval",
        "queueMicrotask",
        "performance",
        "console",
        "navigator",
        "crypto",
        "screen",
        "localStorage",
        "sessionStorage",
        "fetch",
        "XMLHttpRequest",
        "Request",
        "Response",
        "Headers",
        "URL",
        "URLSearchParams",
        "TextEncoder",
        "TextDecoder",
        "Blob",
        "FormData",
        "AbortController",
        "EventTarget",
        "Node",
        "Element",
        "HTMLElement",
        "Document",
        "DocumentFragment",
        "MutationObserver",
        "atob",
        "btoa",
    ] {
        let value = vm.get_global(key);
        if !value.is_undefined() {
            window.set_property(String::from(key), value);
        }
    }
    (document, window)
}

fn iframe_doc_create_element(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_synthetic_frame_element_with_tag(vm, vm.current_this.clone(), _args, 0)
}

fn iframe_doc_create_element_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    make_synthetic_frame_element_with_tag(vm, vm.current_this.clone(), args, 1)
}

fn iframe_doc_create_text_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = arg_string(vm, args, 0);
    let obj = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
    obj.set_property(String::from("__nodeId"), JsValue::Number(-9999.0));
    obj.set_property(String::from("nodeType"), JsValue::Number(3.0));
    obj.set_property(
        String::from("nodeName"),
        JsValue::String(String::from("#text").into()),
    );
    obj.set_property(String::from("data"), JsValue::String(text.clone().into()));
    obj.set_property(String::from("textContent"), JsValue::String(text.into()));
    obj.set_property(String::from("parentNode"), JsValue::Null);
    obj
}

fn iframe_doc_create_document_fragment(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let obj = make_synthetic_frame_element(vm, vm.current_this.clone());
    obj.set_property(String::from("nodeType"), JsValue::Number(11.0));
    obj.set_property(
        String::from("nodeName"),
        JsValue::String(String::from("#document-fragment").into()),
    );
    obj.set_property(
        String::from("tagName"),
        JsValue::String(String::from("#document-fragment").into()),
    );
    obj
}

fn iframe_doc_import_node(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    args.first().cloned().unwrap_or(JsValue::Null)
}

fn iframe_element_get_bounding_client_rect(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    live_frame::refresh_bounds(vm);
    // Detached nodes have no layout box. Honor explicit pixel sizes.
    let dimension = |name| inline_style::cached(&vm.current_this).get_property(name)
        .to_js_string().trim_end_matches("px").parse::<f64>().unwrap_or(0.0).max(0.0);
    let size = |name, fallback| match vm.current_this.get_property(name) {
        JsValue::Number(n) => n,
        _ => fallback,
    };
    let width = size("offsetWidth", dimension("width"));
    let height = size("offsetHeight", dimension("height"));
    let x = size("offsetLeft", 0.0);
    let y = size("offsetTop", 0.0);
    let rect = JsValue::new_object();
    for (key, value) in [
        ("x", x),
        ("y", y),
        ("left", x),
        ("top", y),
        ("width", width),
        ("height", height),
        ("right", x + width),
        ("bottom", y + height),
    ] {
        rect.set_property(String::from(key), JsValue::Number(value));
    }
    rect
}

fn iframe_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

fn iframe_get_computed_style(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let style = inline_style::cached(&target);
    if style.is_undefined() || style.is_null() {
        let style = make_css_style_declaration(vm, -9999);
        if !target.get_property("__childNode").is_undefined() {
            target.set_hidden_property("style".into(), style.clone());
        }
        style
    } else {
        style
    }
}

fn iframe_element_append_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    if let Some(children) = fragment_children(&child) {
        for fragment_child in children {
            iframe_append_child_ref(&vm.current_this, fragment_child);
        }
        return child;
    }
    iframe_append_child_ref(&vm.current_this, child.clone());
    child
}

fn iframe_element_remove_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    iframe_remove_child_ref(&vm.current_this, &child);
    clear_js_parent_links(&child);
    child
}

fn iframe_element_insert_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    let reference = args.get(1).cloned().unwrap_or(JsValue::Null);
    if reference.is_null() || reference.is_undefined() {
        iframe_append_child_ref(&vm.current_this, child.clone());
    } else {
        iframe_insert_child_before_ref(&vm.current_this, child.clone(), &reference);
    }
    child
}

fn iframe_element_replace_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let new_child = args.first().cloned().unwrap_or(JsValue::Null);
    let old_child = args.get(1).cloned().unwrap_or(JsValue::Null);
    if !old_child.is_null() && !old_child.is_undefined() {
        iframe_remove_child_ref(&vm.current_this, &old_child);
        clear_js_parent_links(&old_child);
    }
    iframe_append_child_ref(&vm.current_this, new_child);
    old_child
}

fn iframe_element_set_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut name = arg_string(vm, args, 0);
    let value = arg_string(vm, args, 1);
    if name == "className" {
        name = String::from("class");
    }
    iframe_set_attribute_on(&vm.current_this, &name, &value);
    JsValue::Undefined
}

fn iframe_element_get_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut name = arg_string(vm, args, 0);
    if name == "className" {
        name = String::from("class");
    }
    iframe_get_attribute_from(&vm.current_this, &name)
}

fn iframe_element_remove_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut name = arg_string(vm, args, 0);
    if name == "className" {
        name = String::from("class");
    }
    if let JsValue::Object(attrs) = vm.current_this.get_property("__frameAttrs") {
        attrs.borrow_mut().properties.remove(&name);
    }
    match name.as_str() {
        "class" => {
            vm.current_this
                .set_property(String::from("className"), JsValue::String(String::new().into()));
            let class_list = vm.current_this.get_property("classList");
            class_list.set_property(String::from("__value"), JsValue::String(String::new().into()));
        }
        "id" => vm
            .current_this
            .set_property(String::from("id"), JsValue::String(String::new().into())),
        _ => {}
    }
    JsValue::Undefined
}

fn iframe_element_has_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(!iframe_element_get_attribute(vm, args).is_null())
}

fn iframe_element_matches(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let selector = arg_string(vm, args, 0);
    JsValue::Bool(iframe_matches_selector(&vm.current_this, &selector))
}

fn iframe_element_closest(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let selector = arg_string(vm, args, 0);
    if iframe_matches_selector(&vm.current_this, &selector) {
        vm.current_this.clone()
    } else {
        JsValue::Null
    }
}

fn iframe_element_clone_node(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let owner = vm.current_this.get_property("ownerDocument");
    let clone = make_synthetic_frame_element(vm, owner);
    for key in [
        "nodeName",
        "tagName",
        "id",
        "className",
        "value",
        "textContent",
    ] {
        clone.set_property(String::from(key), vm.current_this.get_property(key));
    }
    clone
}

fn iframe_append_child_ref(parent: &JsValue, child: JsValue) {
    let old_parent = child.get_property("parentNode");
    if !old_parent.is_null() && !old_parent.is_undefined() {
        iframe_remove_child_ref(&old_parent, &child);
    }
    let children = parent.get_property("children");
    if let JsValue::Array(arr) = &children {
        arr.borrow_mut().push(child);
        refresh_element_children_metadata(parent);
    }
}

fn iframe_insert_child_before_ref(parent: &JsValue, child: JsValue, reference: &JsValue) {
    let old_parent = child.get_property("parentNode");
    if !old_parent.is_null() && !old_parent.is_undefined() {
        iframe_remove_child_ref(&old_parent, &child);
    }
    let children = parent.get_property("children");
    if let JsValue::Array(arr) = &children {
        let mut arr_mut = arr.borrow_mut();
        let existing = arr_mut
            .elements
            .iter()
            .find(|(_, value)| same_js_reference(value, &child))
            .map(|(idx, _)| *idx);
        if let Some(idx) = existing {
            arr_mut.elements.remove(&idx);
        }
        let insert_idx = arr_mut
            .elements
            .iter()
            .find(|(_, value)| same_js_reference(value, reference))
            .map(|(idx, _)| *idx)
            .unwrap_or(arr_mut.length);
        arr_mut.insert_and_shift(insert_idx, child);
        drop(arr_mut);
        refresh_element_children_metadata(parent);
    }
}

fn iframe_remove_child_ref(parent: &JsValue, child: &JsValue) -> bool {
    let children = parent.get_property("children");
    let mut removed = false;
    if let JsValue::Array(arr) = &children {
        let mut arr_mut = arr.borrow_mut();
        let mut next = Vec::new();
        for value in arr_mut.elements.values() {
            if same_js_reference(value, child) {
                removed = true;
            } else {
                next.push(value.clone());
            }
        }
        arr_mut.elements.clear();
        arr_mut.length = 0;
        for value in next {
            arr_mut.push(value);
        }
        drop(arr_mut);
        refresh_element_children_metadata(parent);
    }
    removed
}

fn same_js_reference(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Object(a), JsValue::Object(b)) => Rc::ptr_eq(a, b),
        (JsValue::Array(a), JsValue::Array(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

fn iframe_set_attribute_on(target: &JsValue, name: &str, value: &str) {
    target.get_property("__frameAttrs").set_property(String::from(name), JsValue::String(String::from(value).into()));
    match name {
        "class" => {
            target.set_property(
                String::from("className"),
                JsValue::String(String::from(value).into()),
            );
            let class_list = target.get_property("classList");
            class_list.set_property(
                String::from("__value"),
                JsValue::String(String::from(value).into()),
            );
        }
        "id" => target.set_property(String::from("id"), JsValue::String(String::from(value).into())),
        "value" => target.set_property(String::from("value"), JsValue::String(String::from(value).into())),
        _ => {}
    }
}

fn iframe_get_attribute_from(target: &JsValue, name: &str) -> JsValue {
    if name == "class" {
        let value = target.get_property("className");
        return if value.is_undefined() {
            JsValue::Null
        } else {
            value
        };
    }
    let value = target.get_property("__frameAttrs").get_property(name);
    if value.is_undefined() {
        JsValue::Null
    } else {
        value
    }
}

fn iframe_matches_selector(target: &JsValue, selector: &str) -> bool {
    let selector = selector.trim();
    if selector.is_empty() {
        return false;
    }
    if let Some(id) = selector.strip_prefix('#') {
        return target.get_property("id").to_js_string() == id;
    }
    if let Some(class_name) = selector.strip_prefix('.') {
        return target
            .get_property("className")
            .to_js_string()
            .split_whitespace()
            .any(|class| class == class_name);
    }
    target
        .get_property("tagName")
        .to_js_string()
        .eq_ignore_ascii_case(selector)
}

fn make_synthetic_frame_element_with_tag(
    vm: &mut Vm,
    owner_document: JsValue,
    args: &[JsValue],
    tag_arg_index: usize,
) -> JsValue {
    let el = make_synthetic_frame_element(vm, owner_document);
    let raw = arg_string(vm, args, tag_arg_index);
    let tag = if raw.is_empty() {
        String::from("DIV")
    } else {
        raw.to_ascii_uppercase()
    };
    el.set_property(String::from("nodeName"), JsValue::String(tag.clone().into()));
    el.set_property(String::from("tagName"), JsValue::String(tag.into()));
    el
}

fn make_synthetic_frame_element(vm: &mut Vm, owner_document: JsValue) -> JsValue {
    let obj = frame_element_fields(owner_document, "DIV".into());
    obj.set_property(
        String::from("classList"),
        classlist::make_class_list(vm, -9999, ""),
    );
    obj.set_property(String::from("style"), make_css_style_declaration(vm, -9999));
    install_frame_methods(&obj);
    obj
}

fn frame_element_fields(owner_document: JsValue, tag: String) -> JsValue {
    let obj = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
    obj.set_hidden_property(String::from("__frameAttrs"), JsValue::new_object());
    obj.set_property(String::from("__nodeId"), JsValue::Number(-9999.0));
    obj.set_property(String::from("nodeType"), JsValue::Number(1.0));
    obj.set_property(
        String::from("nodeName"),
        JsValue::String(tag.clone().into()),
    );
    obj.set_property("localName".into(), JsValue::String(tag.to_ascii_lowercase().into()));
    obj.set_property(
        String::from("tagName"),
        JsValue::String(tag.into()),
    );
    obj.set_property(String::from("ownerDocument"), owner_document);
    obj.set_property(String::from("value"), JsValue::String(String::new().into()));
    obj.set_property(String::from("textContent"), JsValue::String(String::new().into()));
    obj.set_property(String::from("className"), JsValue::String(String::new().into()));
    obj.set_property(String::from("id"), JsValue::String(String::new().into()));
    obj.set_property(String::from("shadowRoot"), JsValue::Null);
    obj.set_property(String::from("children"), make_array(Vec::new()));
    obj.set_property(String::from("childNodes"), make_array(Vec::new()));
    obj.set_property(String::from("firstChild"), JsValue::Null);
    obj.set_property(String::from("lastChild"), JsValue::Null);
    obj.set_property(String::from("parentNode"), JsValue::Null);
    obj
}

fn install_frame_methods(obj: &JsValue) {
    obj.set_property(
        String::from("querySelector"),
        native_fn("querySelector", frame_dom::query_selector),
    );
    obj.set_property(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", frame_dom::query_selector_all),
    );
    obj.set_property(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", frame_dom::get_elements_by_tag_name),
    );
    obj.set_property(
        String::from("getBoundingClientRect"),
        native_fn(
            "getBoundingClientRect",
            iframe_element_get_bounding_client_rect,
        ),
    );
    obj.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", frame_dom::dispatch),
    );
    obj.set_property(
        String::from("appendChild"),
        native_fn("appendChild", iframe_element_append_child),
    );
    obj.set_property(
        String::from("removeChild"),
        native_fn("removeChild", iframe_element_remove_child),
    );
    obj.set_property(
        String::from("insertBefore"),
        native_fn("insertBefore", iframe_element_insert_before),
    );
    obj.set_property(
        String::from("replaceChild"),
        native_fn("replaceChild", iframe_element_replace_child),
    );
    obj.set_property(
        String::from("setAttribute"),
        native_fn("setAttribute", iframe_element_set_attribute),
    );
    obj.set_property(
        String::from("getAttribute"),
        native_fn("getAttribute", iframe_element_get_attribute),
    );
    obj.set_property(
        String::from("removeAttribute"),
        native_fn("removeAttribute", iframe_element_remove_attribute),
    );
    obj.set_property(
        String::from("hasAttribute"),
        native_fn("hasAttribute", iframe_element_has_attribute),
    );
    obj.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", frame_dom::add_listener),
    );
    obj.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", frame_dom::remove_listener),
    );
    obj.set_property(
        String::from("matches"),
        native_fn("matches", iframe_element_matches),
    );
    obj.set_property(
        String::from("closest"),
        native_fn("closest", iframe_element_closest),
    );
    obj.set_property(
        String::from("cloneNode"),
        native_fn("cloneNode", iframe_element_clone_node),
    );
    obj.set_property(String::from("click"), native_fn("click", frame_dom::click));
    obj.set_property(String::from("focus"), native_fn("focus", frame_dom::focus));
    obj.set_property(String::from("blur"), native_fn("blur", iframe_noop));
    obj.set_property(
        String::from("scrollIntoView"),
        native_fn("scrollIntoView", iframe_noop),
    );
}

/// toggleAttribute preserves the value when force matches current presence.
fn el_toggle_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let name = attribute_name(vm, name);
    if name.is_empty() || name.bytes().any(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>' | 0)) {
        vm.throw_native(vm.make_error("InvalidCharacterError"));
        return JsValue::Undefined;
    }
    let key = JsValue::String(name.into());
    let exists = !el_get_attribute(vm, core::slice::from_ref(&key)).is_null();
    let enable = args.get(1).map_or(!exists, JsValue::to_boolean);
    if enable && !exists {
        el_set_attribute(vm, &[key, JsValue::String(String::new().into())]);
    } else if !enable && exists {
        el_remove_attribute(vm, &[key]);
    }
    JsValue::Bool(enable)
}

pub(super) fn el_remove_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let mut name = arg_string(vm, args, 0);
    name = attribute_name(vm, name);
    if name == "className" {
        name = String::from("class");
    }

    if name.eq_ignore_ascii_case("value") {
        let default = vm.current_this.get_property(DEFAULT_VALUE);
        if !default.is_undefined() {
            if !default.is_null() {
                super::mutation_observer::attribute(vm, &vm.current_this.clone(), "value", &default);
            }
            vm.current_this.set_hidden_property(DEFAULT_VALUE.into(), JsValue::Null);
            refresh_attribute_map(vm, &vm.current_this.clone());
            components::attribute_changed(vm, &name, default, JsValue::Null);
            return JsValue::Undefined;
        }
    }

    let old = super::live_attribute(vm, nid, &name);
    if !old.is_null() {
        super::mutation_observer::attribute(vm, &vm.current_this.clone(), &name, &old);
    }
    update_dataset(&vm.current_this, &name, None);
    if name.eq_ignore_ascii_case("style") {
        inline_style::refresh(&vm.current_this, "");
    } else if name.eq_ignore_ascii_case("class") {
        cache_class(&vm.current_this, &JsValue::Null);
    } else if name.eq_ignore_ascii_case("id") {
        name.make_ascii_lowercase();
        cache_id(&vm.current_this, JsValue::Null);
    } else if name.eq_ignore_ascii_case("dir") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__dirAttribute".into(), JsValue::Null);
    } else if name.eq_ignore_ascii_case("hidden") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__hiddenAttribute".into(), JsValue::Null);
    } else if name.eq_ignore_ascii_case("async") {
        name.make_ascii_lowercase();
    } else if name.eq_ignore_ascii_case("nomodule") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__noModuleAttribute".into(), JsValue::Null);
    }
    if let Some(bridge) = get_bridge(vm) {
        if nid < 0 {
            if let Some(vn) = bridge.get_virtual_mut(nid) {
                vn.attrs.retain(|(k, _)| k != &name);
            }
        }
        bridge
            .mutations
            .push(DomMutation::RemoveAttribute { node_id: nid, name: name.clone() });
    }
    refresh_attribute_map(vm, &vm.current_this.clone());
    if !old.is_null() {
        components::attribute_changed(vm, &name, old, JsValue::Null);
    }
    JsValue::Undefined
}

fn node_attributes(vm: &mut Vm, id: i64) -> Vec<(String, String)> {
    let Some(bridge) = get_bridge(vm) else { return Vec::new() };
    let Some(real) = bridge.resolve_node_id(id) else {
        return bridge.get_virtual(id).map(|node| node.attrs.iter()
            .filter(|(name, _)| !name.starts_with('\0')).cloned().collect()).unwrap_or_default();
    };
    // With what scripts changed before the next commit.
    let query = super::selector::Query::live(bridge, 0);
    let mut list: Vec<(String, String)> = query.pending.attributes(bridge.dom(), real).iter().filter(|a| !a.name.starts_with('\0'))
        .map(|a| (a.name.clone(), a.value.clone())).collect();
    let known = list.iter().position(|(name, _)| name == "style");
    if let Some(css) = inline_style::with_writes(bridge, real, known.map_or("", |at| &list[at].1)) {
        match known {
            Some(at) => list[at].1 = css,
            None => list.push(("style".into(), css)),
        }
    }
    list
}

fn attribute_node(owner: &JsValue, name: String, value: String) -> JsValue {
    let attr = JsValue::new_object();
    attr.set_property("nodeType".into(), JsValue::Number(2.));
    attr.set_property("nodeName".into(), JsValue::String(name.clone().into()));
    attr.set_property("name".into(), JsValue::String(name.into()));
    attr.set_property("nodeValue".into(), JsValue::String(value.clone().into()));
    attr.set_property("value".into(), JsValue::String(value.into()));
    attr.set_property("ownerElement".into(), owner.clone());
    // Always true. Old versions of jQuery ignore attributes without it.
    attr.set_hidden_property("specified".into(), JsValue::Bool(true));
    attr
}

fn el_attribute_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let JsValue::Array(map) = el_attributes(vm, &[]) else { return JsValue::Null };
    let map = map.borrow();
    let found = map.elements.values()
        .find(|attr| attr.get_property("name").to_js_string().eq_ignore_ascii_case(&name));
    found.cloned().unwrap_or(JsValue::Null)
}

const ATTRIBUTE_MAP: &str = "\0attributes";

/// The element's NamedNodeMap: one live object, whose Attr nodes stay the
/// same while their attribute exists.
fn el_attributes(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    let known = owner.get_property(ATTRIBUTE_MAP);
    if matches!(known, JsValue::Array(_)) {
        refresh_attribute_map(vm, &owner);
        return known;
    }
    let map = super::lists::make(vm, super::lists::List::Attributes, Vec::new());
    map.set_hidden_property("__attributeOwner".into(), owner.clone());
    owner.set_hidden_property(ATTRIBUTE_MAP.into(), map.clone());
    refresh_attribute_map(vm, &owner);
    map
}

/// NamedNodeMap.prototype (DOM, 4.9.1).
pub(super) fn attribute_map_prototype(vm: &Vm) -> JsObject {
    let mut proto = JsObject::new();
    proto.prototype = Some(vm.object_proto.clone());
    proto.internal_tag = Some(libjs::vm::NAMED_TAG.into());
    proto.set("item".into(), native_fn("item", |vm, args| {
        let n = args.first().map_or(0., JsValue::to_number);
        if n < 0. {
            return JsValue::Null;
        }
        lookup_attribute(vm, |idx, _| idx == n as usize)
    }));
    proto.set("getNamedItem".into(), native_fn("getNamedItem", |vm, args| {
        let name = arg_string(vm, args, 0);
        lookup_attribute(vm, |_, key| key.eq_ignore_ascii_case(&name))
    }));
    proto.set("setNamedItem".into(), native_fn("setNamedItem", |vm, args| {
        on_attribute_owner(vm, args, el_set_attribute_node)
    }));
    proto.set("removeNamedItem".into(), native_fn("removeNamedItem", |vm, args| {
        let name = arg_string(vm, args, 0);
        let attr = lookup_attribute(vm, |_, key| key.eq_ignore_ascii_case(&name));
        on_attribute_owner(vm, &[attr], el_remove_attribute_node)
    }));
    proto
}

fn on_attribute_owner(vm: &mut Vm, args: &[JsValue], run: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let owner = vm.current_this.get_property("__attributeOwner");
    let map = core::mem::replace(&mut vm.current_this, owner);
    let result = run(vm, args);
    vm.current_this = map;
    result
}

/// Bring a map that a script holds up to date after an attribute changed.
fn refresh_attribute_map(vm: &mut Vm, owner: &JsValue) {
    let JsValue::Array(map) = owner.get_property(ATTRIBUTE_MAP) else { return };
    let mut known: Vec<JsValue> = map.borrow().elements.values().cloned().collect();
    let current = node_attributes(vm, extract_node_id(owner));
    let mut nodes = Vec::with_capacity(current.len());
    for (name, value) in current {
        match known.iter().position(|attr| attr.get_property("name").to_js_string() == name) {
            Some(at) => {
                let attr = known.swap_remove(at);
                let value = JsValue::String(value.into());
                attr.set_property("value".into(), value.clone());
                attr.set_property("nodeValue".into(), value);
                nodes.push(attr);
            }
            None => nodes.push(attribute_node(owner, name, value)),
        }
    }
    for removed in known {
        removed.set_property("ownerElement".into(), JsValue::Null);
    }
    let mut map = map.borrow_mut();
    map.length = nodes.len();
    map.elements = libjs::value::JsArray::from_vec(nodes).elements;
}

/// Keep the indexed Attr object when possible, but resolve the current
/// attribute value even if the script retained a map across mutations.
fn lookup_attribute(vm: &mut Vm, matches: impl Fn(usize, &str) -> bool) -> JsValue {
    let owner = vm.current_this.get_property("__attributeOwner");
    let id = extract_node_id(&owner);
    if id == -9999 {
        return JsValue::Null;
    }
    let Some((index, (name, value))) = node_attributes(vm, id)
        .into_iter().enumerate().find(|(i, (name, _))| matches(*i, name))
    else {
        return JsValue::Null;
    };
    if let JsValue::Array(items) = &vm.current_this {
        let existing = items.borrow().get(index);
        if existing.get_property("name").to_js_string() == name
            && existing.get_property("ownerElement").strict_eq(&owner)
        {
            existing.set_property("value".into(), JsValue::String(value.clone().into()));
            existing.set_property("nodeValue".into(), JsValue::String(value.into()));
            return existing;
        }
    }
    attribute_node(&owner, name, value)
}

#[cfg(all(test, feature = "host"))]
#[test]
fn attribute_map_lookup_observes_pending_edits() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main title=one></main>");
    page.execute_js(&[String::from(r#"
        const m = document.querySelector("main");
        const a = m.attributes;
        const t = a.getNamedItem("TITLE");
        console.log(t === a.item(0), t.ownerElement === m, t.value, a.item(5) === null);
        m.setAttribute("title", "two");
        console.log(a.getNamedItem("title") === t, t.nodeValue);
        m.removeAttribute("title");
        console.log(a.getNamedItem("title") === null, a.item(0) === null);
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true one true true two true true");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn attributes_are_found_by_name() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<main title=one data-a=2></main>");
    page.execute_js(&[String::from(r#"
        const m = document.querySelector("main"), a = m.attributes;
        console.log(a.title.value, a["data-a"].value, a.nothing, a.length, [...a].length, a instanceof NamedNodeMap);
        const d = document.createElement("div"); d.setAttribute("onfocusin", "t");
        console.log(d.attributes["onfocusin"].expando, "onfocusin" in d.attributes, String(a));
        a.removeNamedItem("title"); console.log(m.hasAttribute("title"), a.length, a.title);
        const n = document.createAttribute("lang"); n.value = "de"; a.setNamedItem(n); console.log(m.lang, a.lang.value);
    "#)]);
    assert_eq!(page.js_console(), ["one 2 undefined 2 2 true", "undefined true [object NamedNodeMap]", "false 1 undefined", "de de"]);
}

fn el_remove_attribute_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let attr = args.first().cloned().unwrap_or(JsValue::Null);
    if !attr.get_property("ownerElement").strict_eq(&vm.current_this) {
        vm.throw_native(vm.make_error("NotFoundError"));
        return JsValue::Undefined;
    }
    el_remove_attribute(vm, &[attr.get_property("name")]);
    attr.set_property("ownerElement".into(), JsValue::Null);
    attr
}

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

fn attribute_names(vm: &mut Vm) -> Vec<JsValue> {
    let id = this_node_id(vm);
    node_attributes(vm, id).into_iter().map(|(key, _)| JsValue::String(key.into())).collect()
}

fn el_has_attributes(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    JsValue::Bool(!attribute_names(vm).is_empty())
}

fn el_attribute_names(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    make_array(attribute_names(vm))
}

fn el_has_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(!matches!(el_get_attribute(vm, args), JsValue::Null))
}

/// Standalone EventTargets have no DOM node ID. Keep their subscriptions
/// per object so unrelated emitters cannot receive each other's events.
fn update_local_listener(vm: &mut Vm, args: &[JsValue], remove: bool) -> bool {
    let table = vm.current_this.get_property("__eventTargetListeners");
    if !table.is_object() {
        return false;
    }
    let Some(listener) = args.get(1) else { return true };
    let event = arg_string(vm, args, 0);
    let mut listeners = match table.get_property(&event) {
        JsValue::Array(a) => a.borrow().values_vec(),
        _ => Vec::new(),
    };
    let at = listeners.iter().position(|v| v.strict_eq(listener));
    match (remove, at) {
        (true, Some(i)) => { listeners.remove(i); }
        (false, None) => listeners.push(listener.clone()),
        _ => return true,
    }
    table.set_property(event, make_array(listeners));
    true
}

fn el_remove_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if update_local_listener(vm, args, true) {
        return JsValue::Undefined;
    }
    super::native_remove_event_listener(vm, args)
}

fn el_add_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if matches!(args.first(), Some(JsValue::String(name)) if &**name == "slotchange") {
        slots::listening(vm);
    }
    if super::window_event_receiver(vm) {
        return super::window::win_add_event_listener(vm, args);
    }
    if update_local_listener(vm, args, false) {
        return JsValue::Undefined;
    }
    let nid = super::event_target_node_id(vm);
    let event = arg_string(vm, args, 0);
    #[cfg(feature="host")]
    if libjs::debug_flag!("SURF_HOST_TRACE_FRAMES"){
        eprintln!("[frame] listener={event} node={nid}");
    }
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    // Third argument: boolean or EventListenerOptions { capture: bool }.
    // Per W3C DOM §2.9 — defaults to false (bubble phase).
    let (capture, once) = super::listener_options(vm, args);
    if let Some(bridge) = get_bridge(vm) {
        bridge.register_listener(super::event_listener_node_key(nid), event, callback, capture, once);
    }
    JsValue::Undefined
}

// Pointer id 1 is the primary mouse supplied by the UI. Do not let a
// different pointer or an unrelated element release an active capture.
fn mouse_target(vm: &mut Vm, args: &[JsValue]) -> Option<usize> {
    if args.first()?.to_number() != 1.0 {
        return None;
    }
    let id = usize::try_from(this_node_id(vm)).ok()?;
    get_bridge(vm)?.dom().nodes.get(id)?;
    Some(id)
}

fn el_set_pointer_capture(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(id) = mouse_target(vm, args) {
        if let Some(bridge) = get_bridge(vm) {
            let mut mouse = bridge.mouse_pointer.get();
            if mouse.pressed {
                mouse.capture = Some(id);
                bridge.mouse_pointer.set(mouse);
            }
        }
    }
    JsValue::Undefined
}

fn el_has_pointer_capture(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(mouse_target(vm, args).is_some_and(|id| {
        get_bridge(vm).is_some_and(|b| b.mouse_pointer.get().capture == Some(id))
    }))
}

fn el_release_pointer_capture(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(id) = mouse_target(vm, args) {
        if let Some(bridge) = get_bridge(vm) {
            let mut mouse = bridge.mouse_pointer.get();
            if mouse.capture == Some(id) {
                mouse.capture = None;
                bridge.mouse_pointer.set(mouse);
            }
        }
    }
    JsValue::Undefined
}

fn el_focus(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let doc = vm.get_global("document");
    let previous = doc.get_property("__activeElement");
    let id = this_node_id(vm);
    if id == extract_node_id(&previous) {
        return JsValue::Undefined;
    }
    let next = vm.current_this.clone();
    if let JsValue::Object(_) = previous {
        vm.current_this = previous;
        el_blur(vm, &[]);
        vm.current_this = next.clone();
    }
    doc.set_hidden_property("__activeElement".into(), next);
    let target = super::event_listener_node_key(id);
    dispatch_synthetic_event(vm, target, "focus", None);
    dispatch_synthetic_event(vm, target, "focusin", None);
    JsValue::Undefined
}

/// Focus or leave an element on behalf of the user.
pub(super) fn move_focus(vm: &mut Vm, element: JsValue, to: bool) {
    let saved = core::mem::replace(&mut vm.current_this, element);
    if to {
        el_focus(vm, &[]);
    } else {
        el_blur(vm, &[]);
    }
    vm.current_this = saved;
}

fn el_blur(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let doc = vm.get_global("document");
    let id = this_node_id(vm);
    if id == extract_node_id(&doc.get_property("__activeElement")) {
        doc.set_hidden_property("__activeElement".into(), JsValue::Null);
        let target = super::event_listener_node_key(id);
        dispatch_synthetic_event(vm, target, "blur", None);
        dispatch_synthetic_event(vm, target, "focusout", None);
    }
    JsValue::Undefined
}

pub(super) fn el_dispatch_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !args.first().is_some_and(|event| event.is_object() && !vm.get_property_with_proto(event, "type").is_undefined()) {
        vm.throw_native(vm.make_type_error("dispatchEvent requires an Event"));
        return JsValue::Undefined;
    }
    let target = vm.current_this.clone();
    let table = target.get_property("__eventTargetListeners");
    if table.is_object() {
        let event = args.first().cloned().unwrap_or(JsValue::Undefined);
        let name = event.get_property("type").to_js_string();
        event.set_property("target".into(), target.clone());
        event.set_property("currentTarget".into(), target.clone());
        if let JsValue::Array(a) = table.get_property(&name) {
            let callbacks = a.borrow().values_vec();
            for callback in callbacks {
                super::call_event_listener(vm, &callback, &event, &target);
            }
        }
        event.set_property("currentTarget".into(), JsValue::Null);
        return JsValue::Bool(!event.get_property("defaultPrevented").to_boolean());
    }
    let key = if super::window_event_receiver(vm) {
        vm.current_this = vm.get_global("window");
        usize::MAX
    } else {
        super::event_listener_node_key(super::event_target_node_id(vm))
    };
    let event = args.first().cloned().unwrap_or(JsValue::Undefined);
    let event_name = match event.get_property("type") {
        JsValue::String(s) if !s.is_empty() => s,
        _ => return JsValue::Bool(true),
    };
    JsValue::Bool(dispatch_synthetic_event(
        vm,
        key,
        &event_name,
        Some(event),
    ))
}

fn el_click(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let target = vm.current_this.clone();
    if nid == -9999 || target.get_property("__clickInProgress").to_boolean() {
        return JsValue::Undefined;
    }
    if matches!(read_tag_name(vm, nid).as_str(), "INPUT" | "SELECT" | "BUTTON" | "TEXTAREA")
        && !super::live_attribute(vm, nid, "disabled").is_null()
    {
        return JsValue::Undefined;
    }
    target.set_hidden_property("__clickInProgress".into(), JsValue::Bool(true));
    let allowed = dispatch_synthetic_event(vm, super::event_listener_node_key(nid), "click", None);
    if allowed && !super::live_attribute(vm, nid, "popovertarget").is_null() {
        popover::input(vm, "click", &target);
    }
    if allowed {
        // A link follows its address even outside the document.
        if read_tag_name(vm, nid).eq_ignore_ascii_case("a") {
            follow_link(vm, nid);
        } else if let Some(real) = get_bridge(vm).and_then(|b| b.resolve_node_id(nid)) {
            queue_click_default_action(vm, real);
        }
    }
    target.set_hidden_property("__clickInProgress".into(), JsValue::Bool(false));
    JsValue::Undefined
}

pub(super) fn dispatch_synthetic_event(
    vm: &mut Vm,
    node_id: usize,
    event_name: &str,
    event_obj: Option<JsValue>,
) -> bool {
    let default_bubbles = synthetic_event_bubbles(event_name);
    let default_cancelable = synthetic_event_cancelable(event_name);
    let target = vm.current_this.clone();
    let evt = event_obj.unwrap_or_else(|| {
        let data = if matches!(event_name, "focus" | "focusin" | "blur" | "focusout") {
            super::EventData::Focus { related_target_id: None }
        } else {
            super::EventData::Mouse {
                client_x: 0.0, client_y: 0.0, page_x: 0.0, page_y: 0.0,
                screen_x: 0.0, screen_y: 0.0, offset_x: 0.0, offset_y: 0.0, related: None,
                button: 0, buttons: 0, ctrl_key: false, shift_key: false,
                alt_key: false, meta_key: false, detail: 0,
            }
        };
        let event = super::build_event_object(
            vm,
            event_name,
            &data,
            target.clone(),
            default_bubbles,
            default_cancelable,
        );
        if event_name == "click" {
            event.set_property("isTrusted".into(), JsValue::Bool(false));
        }
        event
    });
    let bubbles = match evt.get_property("bubbles") {
        JsValue::Bool(value) => value,
        _ => default_bubbles,
    };
    evt.set_property(String::from("target"), target.clone());

    let mut path = live_event_path(vm, &target, node_id, evt.get_property("composed").to_boolean());
    if evt.get_property("type").to_js_string() == "load" && path.len() > 1 {
        path.retain(|entry| entry.key != usize::MAX);
    }
    // Propagation flags are scoped to this event. A listener may dispatch
    // another event while the outer event is still being delivered.
    let saved = get_bridge(vm).map(|b| {
        let saved = (b.propagation_stopped, b.immediate_stopped);
        b.propagation_stopped = false;
        b.immediate_stopped = false;
        saved
    });
    for entry in path.iter().skip(1).rev() {
        if synthetic_event_stopped(vm) {
            break;
        }
        dispatch_ancestor(vm, &evt, &path, entry, event_name, true);
    }

    if !synthetic_event_stopped(vm) {
        expose_event_path(&evt, &path, &path[0], 2.0);
        let callbacks = synthetic_event_callbacks(vm, node_id, event_name, None);
        // A handler may replace itself. The new one waits for the next event.
        let direct_inline_called = callbacks.iter().any(|cb| {
            cb.inline || synthetic_event_listener_matches_property(vm, &target, event_name, &cb.callback)
        });
        for cb in callbacks {
            cb.invoke(vm, &evt, &target);
            if synthetic_event_immediate_stopped(vm) {
                break;
            }
        }

        if !direct_inline_called && !synthetic_event_immediate_stopped(vm) {
            let inline_name = alloc::format!("on{}", event_name);
            let inline = vm.get_property_invoking_getter(&target, &inline_name);
            if matches!(inline, JsValue::Function(_) | JsValue::Object(_)) {
                super::call_event_listener(vm, &inline, &evt, &target);
            }
        }
    }

    for entry in path.iter().skip(1) {
        if synthetic_event_stopped(vm) {
            break;
        }
        if bubbles || entry.at_host {
            dispatch_ancestor(vm, &evt, &path, entry, event_name, false);
        }
    }

    clear_event_path(&evt, &path);
    if let (Some(b), Some((stopped, immediate))) = (get_bridge(vm), saved) {
        b.propagation_stopped = stopped;
        b.immediate_stopped = immediate;
    }
    !evt.get_property("defaultPrevented").to_boolean()
}

fn synthetic_event_bubbles(event_name: &str) -> bool {
    !matches!(
        event_name,
        "close" | "cancel" | "focus" | "blur" | "scroll" | "load" | "unload" | "error" | "mouseenter" | "mouseleave" | "pointerenter" | "pointerleave"
    )
}

fn synthetic_event_cancelable(event_name: &str) -> bool {
    !matches!(event_name, "close" | "focus" | "focusin" | "blur" | "focusout" | "scroll" | "load" | "unload")
}

pub(super) struct EventPathEntry {
    pub(super) key: usize,
    pub(super) node: JsValue,
    target: JsValue,
    visible_from: usize,
    at_host: bool,
}

// Snapshot the live tree before callbacks run. A listener is free to move
// the target and children can still have virtual IDs until the next layout.
pub(super) fn live_event_path(vm: &mut Vm, source: &JsValue, key: usize, composed: bool) -> Vec<EventPathEntry> {
    let document = vm.get_global("document");
    let mut node = source.clone();
    let mut target = source.clone();
    let mut visible_from = 0;
    let mut at_host = false;
    let mut path = Vec::new();
    let mut seen = alloc::collections::BTreeSet::new();
    loop {
        let id = extract_node_id(&node);
        let at_document = node.strict_eq(&document) || id == 0;
        let key = if path.is_empty() { key } else if at_document { 0 } else { super::event_listener_node_key(id) };
        if !seen.insert(key) {
            break;
        }
        path.push(EventPathEntry {
            key,
            node: if at_document { document.clone() } else { node.clone() },
            target: target.clone(),
            visible_from,
            at_host,
        });
        if at_document {
            path.push(EventPathEntry {
                key: usize::MAX, node: vm.get_global("window"), target, visible_from, at_host: false,
            });
            break;
        }
        let host = node.get_property("__shadowHost");
        at_host = host.is_object();
        node = if at_host {
            if !composed {
                break;
            }
            if node.get_property("mode").to_js_string() == "closed" {
                visible_from = path.len();
            }
            target = host.clone();
            host
        } else {
            live_parent(vm, &node)
        };
        if !node.is_object() {
            break;
        }
    }
    path
}

pub(super) fn composed_path(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    // Each call returns an independent snapshot, empty after dispatch.
    match vm.current_this.get_property("__eventPath") {
        JsValue::Array(a) => make_array(a.borrow().values_vec()),
        _ => make_array(Vec::new()),
    }
}

pub(super) fn expose_event_path(evt: &JsValue, path: &[EventPathEntry], entry: &EventPathEntry, phase: f64) {
    let visible = path[entry.visible_from..].iter().map(|e| e.node.clone()).collect();
    evt.set_hidden_property("__eventPath".into(), make_array(visible));
    evt.set_property("target".into(), entry.target.clone());
    evt.set_property("currentTarget".into(), entry.node.clone());
    evt.set_property("eventPhase".into(), JsValue::Number(if entry.at_host { 2.0 } else { phase }));
}

pub(super) fn clear_event_path(evt: &JsValue, path: &[EventPathEntry]) {
    evt.set_hidden_property("__eventPath".into(), JsValue::Undefined);
    evt.set_property("currentTarget".into(), JsValue::Null);
    evt.set_property("eventPhase".into(), JsValue::Number(0.0));
    evt.set_property("target".into(), path.last().unwrap().target.clone());
}

fn dispatch_ancestor(vm: &mut Vm, evt: &JsValue, path: &[EventPathEntry], entry: &EventPathEntry, name: &str, capture: bool) {
    let callbacks = synthetic_event_callbacks(vm, entry.key, name, Some(capture));
    if callbacks.is_empty() {
        return;
    }
    let phase = if capture { 1.0 } else { 3.0 };
    expose_event_path(evt, path, entry, phase);
    for cb in callbacks {
        cb.invoke(vm, evt, &entry.node);
        if synthetic_event_immediate_stopped(vm) {
            break;
        }
    }
}

pub(super) fn synthetic_event_callbacks(
    vm: &mut Vm,
    node_id: usize,
    event_name: &str,
    capture: Option<bool>,
) -> Vec<super::EventListener> {
    if let Some(bridge) = get_bridge(vm) {
        bridge.listeners_of(node_id)
            .filter(|listener| {
                listener.event == event_name
                    && capture.map_or(true, |wanted| listener.capture == wanted)
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    }
}

fn synthetic_event_listener_matches_property(
    vm: &mut Vm,
    target: &JsValue,
    event_name: &str,
    callback: &JsValue,
) -> bool {
    let inline_name = alloc::format!("on{}", event_name);
    let inline = vm.get_property_invoking_getter(target, &inline_name);
    matches!(inline, JsValue::Function(_) | JsValue::Object(_)) && inline.strict_eq(callback)
}

fn synthetic_event_stopped(vm: &mut Vm) -> bool {
    get_bridge(vm)
        .map(|bridge| bridge.propagation_stopped || bridge.immediate_stopped)
        .unwrap_or(false)
}

fn synthetic_event_immediate_stopped(vm: &mut Vm) -> bool {
    get_bridge(vm)
        .map(|bridge| bridge.immediate_stopped)
        .unwrap_or(false)
}

fn follow_link(vm: &mut Vm, node: i64) {
    let JsValue::String(href) = read_attribute(vm, node, "href") else { return };
    let wish = match read_attribute(vm, node, "download") {
        JsValue::String(name) => Some(String::from(name)),
        _ => None,
    };
    let Some(bridge) = get_bridge(vm).filter(|_| !href.trim().is_empty()) else { return };
    let download = wish.map(|name| super::Download { data: bridge.media.borrow().blob(&href), name });
    bridge.pending_navigation_requests.push(super::PendingNavigationRequest { url: href.into(), replace: false, download });
}

fn queue_click_default_action(vm: &mut Vm, node_id: usize) {
    let tag = read_tag_name(vm, node_id as i64).to_ascii_lowercase();
    if tag == "a" {
        return follow_link(vm, node_id as i64);
    }

    let ty = match read_attribute(vm, node_id as i64, "type") {
        JsValue::String(s) => s.to_ascii_lowercase(),
        _ => String::new(),
    };
    if tag == "input" && ty == "file" {
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(crate::js::DomMutation::ChooseFiles { node_id });
        }
        return;
    }
    let is_submit = match tag.as_str() {
        "input" => ty.is_empty() || ty == "submit" || ty == "image",
        "button" => ty.is_empty() || ty == "submit",
        _ => false,
    };
    let is_reset = match tag.as_str() {
        "input" | "button" => ty == "reset",
        _ => false,
    };
    if !is_submit && !is_reset {
        return;
    }
    let Some(form_id) = find_form_for_click_default(vm, node_id) else {
        return;
    };
    if is_submit && dialog::script_submit(vm, form_id as i64, Some(node_id as i64), true) {
        return;
    }
    if let Some(bridge) = get_bridge(vm) {
        if is_reset {
            bridge.mutations.push(crate::js::DomMutation::FormReset {
                form_node_id: form_id,
            });
        } else {
            bridge.mutations.push(crate::js::DomMutation::FormSubmit {
                form_node_id: node_id,
            });
        }
    }
}

fn find_form_for_click_default(vm: &mut Vm, node_id: usize) -> Option<usize> {
    find_form_owner_id(vm, node_id as i64)
}

fn form_owner_element(vm: &mut Vm, node_id: i64) -> JsValue {
    let Some(form_id) = find_form_owner_id(vm, node_id) else {
        return JsValue::Null;
    };
    make_element(vm, form_id as i64)
}

fn find_form_owner_id(vm: &mut Vm, node_id: i64) -> Option<usize> {
    if node_id < 0 {
        return None;
    }
    let node_id = node_id as usize;
    if let JsValue::String(form_attr) = read_attribute(vm, node_id as i64, "form") {
        if let Some(bridge) = get_bridge(vm) {
            let dom = bridge.dom();
            for id in 0..dom.nodes.len() {
                if matches!(dom.tag(id), Some(crate::dom::Tag::Form))
                    && dom.attr(id, "id") == Some(form_attr.as_str())
                {
                    return Some(id);
                }
            }
        }
    }
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if matches!(dom.tag(id), Some(crate::dom::Tag::Form)) {
                return Some(id);
            }
            cur = dom.nodes.get(id).and_then(|n| n.parent);
        }
    }
    None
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

// ── Tree manipulation ──

// Custom elements may inspect or move their siblings during connection.
// Complete the native links first, then deliver reactions in tree order.
fn connect_fragment(vm: &mut Vm, parent: &JsValue, children: &[JsValue]) {
    for child in children {
        if live_parent(vm, child).strict_eq(parent) {
            components::inserted(vm, parent, extract_node_id(child));
        }
    }
}

pub(super) fn el_append_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let parent = vm.current_this.clone();
    if placement::refused(vm, &parent, args.get(..1).unwrap_or(&[JsValue::Undefined])) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &parent);
    frame_dom::adopt(vm, args);
    let parent_id = this_node_id(vm);
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    if let Some(children) = fragment_children(&child) {
        if let Some(bridge) = get_bridge(vm) {
            for fragment_child in &children {
                bridge.mutations.push(DomMutation::AppendChild {
                    parent_id,
                    child_id: extract_node_id(fragment_child),
                });
            }
        }
        let group = super::mutation_observer::group(vm);
        for fragment_child in &children {
            js_append_child(vm, &parent, fragment_child.clone());
        }
        drop(group);
        connect_fragment(vm, &parent, &children);
        return child;
    }

    let child_id = extract_node_id(&child);
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::AppendChild {
            parent_id,
            child_id,
        });
        if parent_id < 0 {
            if let Some(vn) = bridge.get_virtual_mut(parent_id) {
                vn.child_ids.push(child_id);
            }
        }
    }

    js_append_child(vm, &parent, child.clone());
    components::inserted(vm, &parent, child_id);

    child
}

fn el_remove_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if placement::missing(vm, &vm.current_this.clone(), args.first()) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &vm.current_this.clone());
    let parent_id = this_node_id(vm);
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    let child_id = extract_node_id(&child);
    parsed::remember(vm, &child, &child);

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::RemoveChild {
            parent_id,
            child_id,
        });
        if parent_id < 0 {
            if let Some(vn) = bridge.get_virtual_mut(parent_id) {
                vn.child_ids.retain(|&id| id != child_id);
            }
        }
    }

    let parent = vm.current_this.clone();
    js_remove_child(vm, &parent, child_id, &child, false);
    clear_js_parent_links(&child);
    slots::children_changed(vm, &parent);
    components::removed(vm, &child);
    child
}

fn el_insert_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let parent = vm.current_this.clone();
    if placement::refused(vm, &parent, args.get(..1).unwrap_or(&[JsValue::Undefined])) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &parent);
    frame_dom::adopt(vm, args);
    let parent_id = this_node_id(vm);
    let new_node = args.first().cloned().unwrap_or(JsValue::Null);
    let ref_node = args.get(1).cloned().unwrap_or(JsValue::Null);
    let ref_id = extract_node_id(&ref_node);
    if args.len() < 2 {
        vm.throw_native(vm.make_type_error("insertBefore requires 2 arguments"));
        return JsValue::Undefined;
    }
    if !ref_node.is_nullish() && placement::missing(vm, &parent, Some(&ref_node)) {
        return JsValue::Undefined;
    }
    if ref_id != -9999 && extract_node_id(&new_node) == ref_id {
        return new_node;
    }
    if let Some(children) = fragment_children(&new_node) {
        if let Some(bridge) = get_bridge(vm) {
            for fragment_child in &children {
                bridge.mutations.push(DomMutation::InsertBefore {
                    parent_id,
                    new_child_id: extract_node_id(fragment_child),
                    ref_child_id: ref_id,
                });
            }
        }
        let group = super::mutation_observer::group(vm);
        for fragment_child in &children {
            js_insert_before(vm, &parent, fragment_child.clone(), &ref_node);
        }
        drop(group);
        connect_fragment(vm, &parent, &children);
        return new_node;
    }

    let new_id = extract_node_id(&new_node);
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::InsertBefore {
            parent_id,
            new_child_id: new_id,
            ref_child_id: ref_id,
        });
    }

    js_insert_before(vm, &parent, new_node.clone(), &ref_node);
    components::inserted(vm, &parent, new_id);

    new_node
}

fn el_replace_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let parent = vm.current_this.clone();
    if placement::refused(vm, &parent, args.get(..1).unwrap_or(&[JsValue::Undefined])) {
        return JsValue::Undefined;
    }
    if placement::missing(vm, &parent, args.get(1)) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &vm.current_this.clone());
    frame_dom::adopt(vm, args);
    let parent_id = this_node_id(vm);
    let new_node = args.first().cloned().unwrap_or(JsValue::Null);
    let old_node = args.get(1).cloned().unwrap_or(JsValue::Null);
    let new_id = extract_node_id(&new_node);
    let old_id = extract_node_id(&old_node);

    if new_id == old_id {
        return old_node;
    }
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::ReplaceChild {
            parent_id,
            new_child_id: new_id,
            old_child_id: old_id,
        });
    }

    let parent = vm.current_this.clone();
    let group = super::mutation_observer::group(vm);
    js_insert_before(vm, &parent, new_node, &old_node);
    js_remove_child(vm, &parent, old_id, &old_node, false);
    drop(group);
    clear_js_parent_links(&old_node);
    components::removed(vm, &old_node);
    components::inserted(vm, &parent, new_id);
    old_node
}

fn el_clone_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let source = vm.current_this.clone();
    let copy = components::clone_tree(vm, nid, args.first().is_some_and(JsValue::to_boolean));
    parsed::remember(vm, &copy, &source);
    copy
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

/// Prefer the last committed layout over the fallback for detached elements.
pub(super) fn committed_rect(vm: &mut Vm, node_id: i64) -> Option<[i32; 4]> {
    let [x, y, w, h] = laid_out_rect(vm, node_id)?;
    let bridge = get_bridge(vm)?;
    let [across, down] = super::box_scroll::moved(bridge, bridge.geometry_id(node_id)?);
    Some([x + across, y + down, w, h])
}

/// The same without what the script scrolled since the layout.
pub(super) fn laid_out_rect(vm: &mut Vm, node_id: i64) -> Option<[i32; 4]> {
    let bridge = get_bridge(vm)?;
    bridge.update_layout();
    let id = bridge.geometry_id(node_id)?;
    let [x, y, w, h] = bridge.geometry.get(id).copied().flatten()?;
    Some([x, y + super::stuck_by(&bridge.stuck, bridge.dom(), id), w, h])
}

fn detached_text_size(el: &JsValue) -> Option<(f64, f64)> {
    if el.get_property("tagName").to_js_string() != "SPAN" {
        return None;
    }
    let text = el.get_property("firstChild").get_property("__dom_prop_textContent");
    let JsValue::String(text) = text else { return None };
    if text.is_empty() { return None; }
    Some(measure_element_text(el,&text))
}

pub(super) fn measure_element_text(el:&JsValue, text:&str) -> (f64,f64) {
    // Font properties inherit independently, including measurements made
    // before a newly attached span has appeared in a layout snapshot.
    let mut node = el.clone();
    let mut size = None;
    let mut family = String::new();
    for _ in 0..64 {
        let style = inline_style::cached(&node);
        if size.is_none() {
            if let JsValue::String(value) = style.get_property("fontSize") {
                size = value.trim().trim_end_matches("px").parse::<i32>().ok();
            }
        }
        if family.is_empty() {
            if let JsValue::String(value) = style.get_property("fontFamily") {
                family = value.into();
            }
        }
        if size.is_some() && !family.is_empty() {
            break;
        }
        node = node.get_property("parentElement");
        if !matches!(node, JsValue::Object(_)) {
            break;
        }
    }
    let size = size.unwrap_or(16).clamp(1, 512);
    let font = crate::lookup_web_font_variant(&family, 400, false)
        .unwrap_or_else(|| if family.contains("monospace") { 4 } else { 0 });
    let (w, h) = crate::layout::measure_text(&text, crate::style::FontSize::pixels(size), font, false, false);
    (w as f64, h as f64)
}

/// The root element stands for the viewport (CSSOM View §6): its client
/// size is that of the viewport, its scroll size covers at least that.
fn root_dimension(vm: &mut Vm, node: i64, name: &str) -> Option<i32> {
    let bridge = get_bridge(vm)?;
    let id = bridge.resolve_node_id(node)?;
    if bridge.dom().tag(id) != Some(crate::dom::Tag::Html) || bridge.dom().nodes[id].parent.is_some() {
        return None;
    }
    bridge.geometry.get(id).copied().flatten()?;
    let (extent, page_width) = (bridge.geometry.extent, bridge.geometry.page_width);
    let horizontal = name.ends_with("Width");
    // The layout viewport excludes a classic scrollbar.
    let view = if horizontal { page_width } else {
        vm.get_global("window").get_property("innerHeight").to_number() as i32
    };
    if name.starts_with("client") {
        return Some(view);
    }
    let content = extent[usize::from(!horizontal)];
    Some(view.max(content))
}

fn el_dimension(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let width = name.ends_with("Width");
    if let Some(bridge) = get_bridge(vm) {
        bridge.update_layout();
    }
    if !name.starts_with("offset") {
        let node = this_node_id(vm);
        if let Some(size) = root_dimension(vm, node, &name) {
            return JsValue::Number(size as f64);
        }
        if let Some(sizes) = get_bridge(vm).and_then(|b| b.geometry.scroll_sizes.get(&b.geometry_id(node)?)) {
            let axis = usize::from(!width) + 2 * usize::from(name.starts_with("scroll"));
            return JsValue::Number(sizes[axis] as f64);
        }
    }
    if get_bridge(vm).is_some_and(|bridge| bridge.layout_is_current()) {
        let size = committed_rect(vm, this_node_id(vm)).map_or(0, |[_, _, w, h]| if width { w } else { h });
        return JsValue::Number(size as f64);
    }
    // Measuring a run of glyphs commonly happens in the very same script
    // turn as setting textContent. That change is not in the last layout.
    if let Some((w, h)) = detached_text_size(&vm.current_this) {
        return JsValue::Number(if width { w } else { h });
    }
    if let Some([_, _, w, h]) = committed_rect(vm, this_node_id(vm)) {
        return JsValue::Number(if width { w } else { h } as f64);
    }
    let node_id = this_node_id(vm);
    if let Some(value) = get_bridge(vm).and_then(|b| b.revealed_dimension(node_id, &name)) {
        return JsValue::Number(value as f64);
    }
    // Detached nodes have no layout. Keep the rough size scripts relied on.
    let fallback = vm.current_this.get_property(&name);
    if !fallback.is_undefined() || node_id == -9999 {
        return fallback;
    }
    let tag = read_tag_name(vm, node_id);
    let text = |value| if let JsValue::String(s) = value { s } else { String::new().into() };
    let class = text(read_attribute(vm, node_id, "class"));
    let kind = text(read_attribute(vm, node_id, "type"));
    let children = read_child_ids(vm, node_id).len();
    let (w, h) = estimate_box_size(vm, node_id, &tag, &class, children, &kind);
    let size = if width { w } else { h };
    JsValue::Number(if name.starts_with("client") { size.saturating_sub(2) } else { size } as f64)
}

/// CSSOM View, 7: the box that `offsetTop` and `offsetLeft` refer to.
fn offset_parent(bridge: &super::DomBridge, id: usize) -> Option<usize> {
    use crate::{dom::Tag, style::Position};
    let geometry = &bridge.geometry;
    let position = |id: usize| geometry.controls.get(id).map_or(Position::Static, |style| style.position());
    if position(id) == Position::Fixed || geometry.get(id).copied().flatten().is_none() {
        return None;
    }
    bridge.with_layout_dom(|dom| {
        if dom.tag(id) == Some(Tag::Body) {
            return None;
        }
        let mut parent = dom.nodes.get(id)?.parent;
        while let Some(above) = parent {
            let table = matches!(dom.tag(above), Some(Tag::Td | Tag::Th | Tag::Table));
            if dom.tag(above) == Some(Tag::Body)
                || geometry.controls.get(above).is_some_and(|style| style.holds_absolute())
                || table && position(id) == Position::Static
            {
                return Some(above).filter(|_| dom.nodes[above].parent.is_some());
            }
            parent = dom.nodes[above].parent;
        }
        None
    })
}

fn el_offset(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    use crate::{dom::Tag, style::{Display, Position}};
    let name = vm.current_property_name.clone();
    let node = this_node_id(vm);
    let wants_parent = name == "offsetParent";
    let nothing = if wants_parent { JsValue::Null } else { JsValue::Number(0.0) };
    let Some([x, y, _, _]) = laid_out_rect(vm, node) else { return nothing };
    let horizontal = name.ends_with("Left");
    let axis = |(left, top): (i32, i32)| if horizontal { left } else { top };
    let Some(bridge) = get_bridge(vm) else { return nothing };
    let Some(id) = bridge.geometry_id(node) else { return nothing };
    let geometry = &bridge.geometry;
    let border = |id: usize| geometry.controls.get(id).map_or(0, |style| axis(style.border_start()));
    if name.starts_with("client") {
        let inline = geometry.displays.get(id) == Some(&Display::Inline)
            && !geometry.controls.get(id).is_some_and(|style| style.is_blockified());
        return JsValue::Number(if inline { 0 } else { border(id) } as f64);
    }
    let parent = offset_parent(bridge, id);
    if wants_parent {
        return match parent.map(|parent| bridge.script_id(parent)) {
            Some(parent) => make_element(vm, parent),
            None => JsValue::Null,
        };
    }
    // The place in the contents counts, wherever they are scrolled to.
    let unscrolled = |id: usize| { let [x, y] = super::box_scroll::known(bridge, id); axis((x, y)) };
    // Offsets from a static body count from the start of the page.
    let origin = parent.filter(|&parent| {
        geometry.controls.get(parent).is_some_and(|style| style.holds_absolute())
            || bridge.with_layout_dom(|dom| dom.tag(parent) != Some(Tag::Body))
    }).and_then(|parent| {
        let [x, y, _, _] = geometry.get(parent).copied().flatten()?;
        Some(axis((x, y)) + border(parent) + unscrolled(parent))
    });
    JsValue::Number((axis((x, y)) + unscrolled(id) - origin.unwrap_or(0)) as f64)
}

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

fn el_get_bounding_rect(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    let (top, left, width, height) = if let Some([x, y, w, h]) = committed_rect(vm, id) {
        // Client coordinates start at the visible part of the page.
        let scroll = if super::page_scroll::is_fixed(vm, id) { 0. } else { super::page_scroll::offset(vm) };
        let [x, y, w, h] = super::transformed::rect(vm, id).unwrap_or([x, y, w, h].map(f64::from));
        (y - scroll, x, w, h)
    } else if get_bridge(vm).is_some_and(|bridge| bridge.layout_is_current()) {
        (0.0, 0.0, 0.0, 0.0)
    } else if let Some((w, h)) = detached_text_size(&vm.current_this) {
        (0.0, 0.0, w, h)
    } else if let Some([w, h]) = {
        let id = this_node_id(vm);
        get_bridge(vm).and_then(|b| b.revealed_size(id))
    } {
        (0.0, 0.0, w as f64, h as f64)
    } else if vm.current_this.is_object() {
        let mut size = |name: &str| {
            let saved = core::mem::replace(&mut vm.current_property_name, name.into());
            let value = el_dimension(vm, &[]).to_number();
            vm.current_property_name = saved;
            if value.is_nan() { 0.0 } else { value }
        };
        let (width, height) = (size("offsetWidth"), size("offsetHeight"));
        let offset = |name| match vm.current_this.get_property(name) {
            JsValue::Number(n) => n,
            _ => 0.0,
        };
        (offset("offsetTop"), offset("offsetLeft"), width, height)
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };
    rect_object([left, top, width, height])
}

pub(super) fn rect_object([left, top, width, height]: [f64; 4]) -> JsValue {
    let rect = JsValue::new_object();
    rect.set_property(String::from("top"), JsValue::Number(top));
    rect.set_property(String::from("left"), JsValue::Number(left));
    rect.set_property(String::from("bottom"), JsValue::Number(top + height));
    rect.set_property(String::from("right"), JsValue::Number(left + width));
    rect.set_property(String::from("width"), JsValue::Number(width));
    rect.set_property(String::from("height"), JsValue::Number(height));
    rect.set_property(String::from("x"), JsValue::Number(left));
    rect.set_property(String::from("y"), JsValue::Number(top));
    rect
}

fn el_get_client_rects(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let rect = el_get_bounding_rect(vm,args);
    let id = this_node_id(vm);
    let turned = super::transformed::rect(vm, id).is_some();
    if turned {
        return make_array(alloc::vec![rect]);
    }
    if let Some(lines) = super::selection::lines(vm, id) {
        return make_array(lines.into_iter().map(rect_object).collect());
    }
    if rect.get_property("height").to_number() > 0. || rect.get_property("width").to_number() > 0. {
        make_array(alloc::vec![rect])
    } else {
        make_array(Vec::new())
    }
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

// ── ParentNode: prepend / append / replaceChildren (W3C DOM §4.2.6) ──

fn el_prepend(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let args = &text_nodes(vm, args)[..];
    let parent = vm.current_this.clone();
    if placement::refused(vm, &parent, args) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &parent);
    frame_dom::adopt(vm, args);
    let children = expanded(args);
    let mut reference = parent.get_property("firstChild");
    while reference.is_object() && children.iter().any(|child| child.strict_eq(&reference)) {
        reference = reference.get_property("nextSibling");
    }
    let group = super::mutation_observer::group(vm);
    insert_nodes(vm, &parent, &children, &reference);
    drop(group);
    for child in &children {
        components::inserted(vm, &parent, extract_node_id(child));
    }
    JsValue::Undefined
}

/// The nodes with the children of fragments in their place.
fn expanded(nodes: &[JsValue]) -> Vec<JsValue> {
    nodes.iter().flat_map(|node| fragment_children(node).unwrap_or_else(|| alloc::vec![node.clone()])).collect()
}

/// Put nodes before `reference`, or at the end, now and at the next commit.
fn insert_nodes(vm: &mut Vm, parent: &JsValue, children: &[JsValue], reference: &JsValue) {
    let parent_id = extract_node_id(parent);
    let ref_child_id = extract_node_id(reference);
    if children.len() > 1 {
        // Several nodes leave their places before the first one goes in.
        for child in children {
            js_detach_from_old_parent(vm, child);
        }
    }
    for child in children {
        let id = extract_node_id(child);
        if id == -9999 {
            continue;
        }
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(if ref_child_id == -9999 {
                DomMutation::AppendChild { parent_id, child_id: id }
            } else {
                DomMutation::InsertBefore { parent_id, new_child_id: id, ref_child_id }
            });
        }
        js_insert_before(vm, parent, child.clone(), reference);
    }
}

/// ParentNode and ChildNode methods accept strings in place of text nodes.
fn text_nodes(vm: &mut Vm, args: &[JsValue]) -> Vec<JsValue> {
    args.iter()
        .map(|arg| match arg {
            JsValue::Object(node) if node.borrow().properties.get("__nodeId").is_some()
                || !arg.get_property("nodeType").is_undefined() => arg.clone(),
            text => super::document::doc_create_text_node(vm, core::slice::from_ref(text)),
        })
        .collect()
}

fn el_append(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let args = &text_nodes(vm, args)[..];
    if placement::refused(vm, &vm.current_this.clone(), args) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &vm.current_this.clone());
    frame_dom::adopt(vm, args);
    let parent_id = this_node_id(vm);
    let parent_js = vm.current_this.clone();
    let _group = super::mutation_observer::group(vm);
    for arg in args {
        if let Some(children) = fragment_children(arg) {
            for child in &children {
                if let Some(bridge) = get_bridge(vm) {
                    bridge.mutations.push(DomMutation::AppendChild {
                        parent_id,
                        child_id: extract_node_id(child),
                    });
                    if parent_id < 0 {
                        if let Some(vn) = bridge.get_virtual_mut(parent_id) {
                            vn.child_ids.push(extract_node_id(child));
                        }
                    }
                }
                js_append_child(vm, &parent_js, child.clone());
            }
            connect_fragment(vm, &parent_js, &children);
            continue;
        }

        let child_id = extract_node_id(arg);
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(DomMutation::AppendChild {
                parent_id,
                child_id,
            });
            if parent_id < 0 {
                if let Some(vn) = bridge.get_virtual_mut(parent_id) {
                    vn.child_ids.push(child_id);
                }
            }
        }
        js_append_child(vm, &parent_js, arg.clone());
        components::inserted(vm, &parent_js, child_id);
    }
    JsValue::Undefined
}

fn el_replace_children(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let args = &text_nodes(vm, args)[..];
    if placement::refused(vm, &vm.current_this.clone(), args) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &vm.current_this.clone());
    frame_dom::adopt(vm, args);
    let parent_id = this_node_id(vm);
    if let Some(bridge) = get_bridge(vm) {
        // Clear at commit time. A snapshot of DOM children misses nodes
        // appended earlier in this same JS turn, e.g. animation redraws.
        bridge.mutations.push(DomMutation::SetTextContent {
            node_id: parent_id,
            text: String::new(),
        });
        // Append new children.
        for arg in args {
            if let Some(children) = fragment_children(arg) {
                for child in &children {
                    bridge.mutations.push(DomMutation::AppendChild {
                        parent_id,
                        child_id: extract_node_id(child),
                    });
                }
            } else {
                let child_id = extract_node_id(arg);
                bridge.mutations.push(DomMutation::AppendChild {
                    parent_id,
                    child_id,
                });
            }
        }
    }
    let expanded: Vec<JsValue> = args
        .iter()
        .flat_map(|arg| {
            fragment_children(arg).unwrap_or_else(|| {
                let mut single = Vec::new();
                single.push(arg.clone());
                single
            })
        })
        .collect();
    let parent = vm.current_this.clone();
    let before = match js_children(&parent).0 {
        JsValue::Array(nodes) => nodes.borrow().values_vec(),
        _ => Vec::new(),
    };
    js_replace_children(vm, &parent, &expanded);
    slots::children_changed(vm, &parent);
    let address = |node: &JsValue| match node {
        JsValue::Object(node) => alloc::rc::Rc::as_ptr(node) as usize,
        _ => 0,
    };
    let mut kept: Vec<usize> = expanded.iter().map(address).collect();
    kept.sort_unstable();
    for child in &before {
        if kept.binary_search(&address(child)).is_err() {
            components::removed(vm, child);
        }
    }
    for child in &expanded {
        components::inserted(vm, &parent, extract_node_id(child));
    }
    JsValue::Undefined
}

// ── ChildNode: before / after / replaceWith (W3C DOM §4.2.7) ──

fn el_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    insert_siblings(vm, args, false, false)
}

fn el_after(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    insert_siblings(vm, args, true, false)
}

fn el_replace_with(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    insert_siblings(vm, args, false, true)
}

/// The reference node may have moved earlier in this turn. Use the same
/// parent and sibling for the live operation and its later layout commit.
fn insert_siblings(vm: &mut Vm, args: &[JsValue], after: bool, replace: bool) -> JsValue {
    let args = &text_nodes(vm, args)[..];
    let source = vm.current_this.clone();
    let parent = live_parent(vm, &source);
    let parent_id = extract_node_id(&parent);
    // A loose fragment is no node of the document and has no number.
    let loose = parent_id == -9999;
    if loose && fragment_children(&parent).is_none() {
        return JsValue::Undefined;
    }
    if placement::refused(vm, &parent, args) {
        return JsValue::Undefined;
    }
    if !loose {
        ensure_children(vm, &parent);
    }
    let children = expanded(args);
    let keep_source = children.iter().any(|child| child.strict_eq(&source));
    let mut reference = if after || replace {
        vm.get_property_invoking_getter(&source, "nextSibling")
    } else {
        source.clone()
    };
    // A reference moved by this very operation is no longer a stable anchor.
    for _ in 0..children.len() {
        if !reference.is_object() || !children.iter().any(|c| c.strict_eq(&reference)) {
            break;
        }
        reference = vm.get_property_invoking_getter(&reference, "nextSibling");
    }
    if loose {
        super::document::change_fragment(vm, &parent, &children, &reference, (replace && !keep_source).then_some(source));
        return JsValue::Undefined;
    }
    let group = super::mutation_observer::group(vm);
    insert_nodes(vm, &parent, &children, &reference);
    if replace && !keep_source {
        let child_id = extract_node_id(&source);
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(DomMutation::RemoveChild { parent_id, child_id });
        }
        js_remove_child(vm, &parent, child_id, &source, false);
        clear_js_parent_links(&source);
        components::removed(vm, &source);
    }
    drop(group);
    for child in &children {
        components::inserted(vm, &parent, extract_node_id(child));
    }
    JsValue::Undefined
}

// ── insertAdjacentHTML / Element / Text (W3C DOM Parsing §4) ──

/// Throws and returns true if insertAdjacent… does not know the place.
fn unknown_position(vm: &mut Vm, position: &str) -> bool {
    let unknown = !matches!(position, "beforebegin" | "afterbegin" | "beforeend" | "afterend");
    if unknown {
        super::window::exception::throw(vm, "SyntaxError", &alloc::format!("'{position}' is no place to insert at."));
    }
    unknown
}

fn el_insert_adjacent_html(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let position = arg_string(vm, args, 0).to_ascii_lowercase();
    if unknown_position(vm, &position) {
        return JsValue::Undefined;
    }
    let node = vm.current_this.clone();
    let parent = if matches!(position.as_str(), "beforebegin" | "afterend") {
        live_parent(vm, &node)
    } else {
        node
    };
    let context = crate::dom::Tag::from_str(&read_tag_name(vm, extract_node_id(&parent)).to_ascii_lowercase());
    let argument = arg_string(vm, args, 1);
    let fragment = [components::parse_within(vm, &argument, context)];
    match position.as_str() {
        "beforebegin" => insert_siblings(vm, &fragment, false, false),
        "afterbegin" => el_prepend(vm, &fragment),
        "beforeend" => el_append(vm, &fragment),
        "afterend" => insert_siblings(vm, &fragment, true, false),
        _ => JsValue::Undefined,
    }
}

fn el_insert_adjacent_element(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let position = arg_string(vm, args, 0).to_ascii_lowercase();
    if unknown_position(vm, &position) {
        return JsValue::Undefined;
    }
    let element = args.get(1).cloned().unwrap_or(JsValue::Null);
    if extract_node_id(&element) == -9999 {
        return JsValue::Null;
    }

    // Use the same live references for the synchronous wrapper splice and
    // the queued DOM mutation, even when the target is still detached.
    let target = vm.current_this.clone();
    match position.as_str() {
        "beforebegin" | "afterend" => {
            if extract_node_id(&live_parent(vm, &target)) == -9999 {
                return JsValue::Null;
            }
            insert_siblings(vm, &args[1..2], position == "afterend", false);
        }
        "afterbegin" => {
            ensure_children(vm, &target);
            let first = target.get_property("firstChild");
            if first.is_object() {
                return el_insert_before(vm, &[element, first]);
            }
            return el_append_child(vm, &args[1..2]);
        }
        "beforeend" => return el_append_child(vm, &args[1..2]),
        _ => return JsValue::Null,
    }
    element
}

fn el_insert_adjacent_text(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Create a text node and use insertAdjacentElement logic.
    let position = arg_string(vm, args, 0);
    let text = arg_string(vm, args, 1);
    if let Some(bridge) = get_bridge(vm) {
        let text_id = bridge.alloc_virtual_id();
        bridge.virtual_nodes.push(super::VirtualNode {
            id: text_id,
            tag: String::from("#text"),
            attrs: Vec::new(),
            text_content: text,
            child_ids: Vec::new(),
            parent_id: None,
        });
        bridge.mutations.push(DomMutation::CreateElement {
            virtual_id: text_id,
            tag: String::from("#text"),
        });
        // Re-call with the created text node.
        let text_el = make_element(vm, text_id);
        let pos_val = JsValue::String(position.into());
        return el_insert_adjacent_element(vm, &[pos_val, text_el]);
    }
    JsValue::Undefined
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

/// Extract first and last child from a children JsValue (array).
fn get_first_last(children: &JsValue) -> (JsValue, JsValue) {
    if let JsValue::Array(arr) = children {
        let elems = &arr.borrow().elements;
        if !elems.is_empty() {
            let first = elems.values().next().cloned().unwrap_or(JsValue::Null);
            let last = elems.values().next_back().cloned().unwrap_or(JsValue::Null);
            return (first, last);
        }
    }
    (JsValue::Null, JsValue::Null)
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

pub(super) fn refresh_element_children_metadata(parent: &JsValue) {
    let children = parent.get_property("children");
    let ordered_children = match &children {
        JsValue::Array(arr) => arr.borrow().values_vec(),
        _ => Vec::new(),
    };

    let (first, last) = get_first_last(&children);
    if let JsValue::Object(obj) = parent {
        let mut o = obj.borrow_mut();
        set_link(&mut o, "firstChild", first);
        set_link(&mut o, "lastChild", last);
        set_link(&mut o, "childNodes", children.clone());
        let child_element_count = ordered_children
            .iter()
            .filter(|child| child.get_property("nodeType").to_number() == 1.0)
            .count() as f64;
        set_link(&mut o, "childElementCount",
            JsValue::Number(child_element_count),
        );
    }

    for (idx, child) in ordered_children.iter().enumerate() {
        if let JsValue::Object(cobj) = child {
            let prev = if idx > 0 {
                ordered_children[idx - 1].clone()
            } else {
                JsValue::Null
            };
            let next = if idx + 1 < ordered_children.len() {
                ordered_children[idx + 1].clone()
            } else {
                JsValue::Null
            };
            let element = is_element(child);
            let mut c = cobj.borrow_mut();
            set_js_parent(&mut c, parent);
            set_link(&mut c, "previousSibling", prev.clone());
            set_link(&mut c, "nextSibling", next.clone());
            if element {
                set_link(&mut c, "previousElementSibling", prev);
                set_link(&mut c, "nextElementSibling", next);
            }
        }
    }
}

pub(super) fn clear_js_parent_links(child: &JsValue) {
    if let JsValue::Object(cobj) = child {
        let element = is_element(child);
        let mut c = cobj.borrow_mut();
        set_js_parent(&mut c, &JsValue::Null);
        set_link(&mut c, "previousSibling", JsValue::Null);
        set_link(&mut c, "nextSibling", JsValue::Null);
        // Text works these out when asked, see `el_tree_link`.
        if element {
            set_link(&mut c, "previousElementSibling", JsValue::Null);
            set_link(&mut c, "nextElementSibling", JsValue::Null);
        }
    }
}

fn set_js_parent(child: &mut JsObject, parent: &JsValue) {
    // A shallow wrapper can still have a getter reading the pre-commit DOM.
    let element = if is_element(parent) { parent.clone() } else { JsValue::Null };
    set_link(child, "parentNode", parent.clone());
    set_link(child, "parentElement", element);
}

/// Record a tree link. Getters inherited from the prototype read the
/// committed DOM until then, and links never show up among script's own keys.
fn set_link(node: &mut JsObject, name: &str, value: JsValue) {
    match node.properties.get_mut(name) {
        Some(link) if !link.is_accessor() => link.value = value,
        _ => {
            node.properties.insert(name.into(), Property::hidden(value));
            node.invalidate_shape();
        }
    }
}

fn link(node: &JsValue, name: &str, value: JsValue) {
    if let JsValue::Object(node) = node {
        set_link(&mut node.borrow_mut(), name, value);
    }
}

fn is_element(child: &JsValue) -> bool {
    child.get_property("nodeType").to_number() == 1.0
}

fn js_children(parent: &JsValue) -> (JsValue, JsValue) {
    let elements = parent.get_property("children");
    let nodes = parent.get_property("childNodes");
    // Some fragment factories use the same array for both collections.
    // Split it once, retaining the live childNodes array for script references.
    match (&nodes, &elements) {
        (JsValue::Array(a), JsValue::Array(b)) if Rc::ptr_eq(a, b) => {
            let filtered = make_array(
                a.borrow()
                    .elements
                    .values()
                    .filter(|v| is_element(v))
                    .cloned()
                    .collect(),
            );
            link(parent, "children", filtered.clone());
            (nodes, filtered)
        }
        (JsValue::Array(_), _) => (nodes, elements),
        _ => (elements, JsValue::Undefined),
    }
}

/// Where a node is in a list. `node` may be missing when only the ID is known.
fn child_index(array: &JsValue, id: i64, node: Option<&JsValue>) -> Option<usize> {
    let JsValue::Array(arr) = array else {
        return None;
    };
    let arr = arr.borrow();
    // Nearly always the list holds the same object, which is found without
    // reading a property of every sibling.
    if let Some(JsValue::Object(node)) = node {
        let found = arr.elements.iter().find(|(_, v)| matches!(v, JsValue::Object(v) if Rc::ptr_eq(v, node)));
        if let Some((&index, _)) = found {
            return Some(index);
        }
    }
    arr.elements
        .iter()
        .find(|(_, v)| extract_node_id(v) == id)
        .map(|(&i, _)| i)
}

// A splice only changes the two adjoining links and the list endpoints.
// Rewriting every other child's descriptors made repeated append quadratic.
fn splice_child(
    parent: &JsValue,
    array: &JsValue,
    index: usize,
    insert: Option<&JsValue>,
    elements: bool,
) {
    let JsValue::Array(arr) = array else { return };
    let (prev_key, next_key, first_key, last_key) = if elements {
        (
            "previousElementSibling",
            "nextElementSibling",
            "firstElementChild",
            "lastElementChild",
        )
    } else {
        ("previousSibling", "nextSibling", "firstChild", "lastChild")
    };
    let (prev, next, length) = {
        let mut a = arr.borrow_mut();
        if let Some(child) = insert {
            if index == a.length {
                a.push(child.clone());
            } else {
                a.insert_and_shift(index, child.clone());
            }
        } else {
            a.remove_and_shift(index);
        }
        let prev = index
            .checked_sub(1)
            .and_then(|i| a.elements.get(&i))
            .cloned()
            .unwrap_or(JsValue::Null);
        let next = a
            .elements
            .get(&(index + usize::from(insert.is_some())))
            .cloned()
            .unwrap_or(JsValue::Null);
        (prev, next, a.length)
    };
    if let Some(child) = insert {
        link(child, prev_key, prev.clone());
        link(child, next_key, next.clone());
    }
    if !prev.is_null() {
        link(&prev, next_key, insert.unwrap_or(&next).clone());
    }
    if !next.is_null() {
        link(&next, prev_key, insert.unwrap_or(&prev).clone());
    }
    let (first, last) = get_first_last(array);
    link(parent, first_key, first);
    link(parent, last_key, last);
    if elements {
        link(parent, "childElementCount", JsValue::Number(length as f64));
    }
}

pub(super) fn js_remove_child(vm: &mut Vm, parent: &JsValue, child_id: i64, child: &JsValue, moving: bool) {
    if child_id == -9999 {
        return;
    }
    let (nodes, elements) = js_children(parent);
    let child_value = child;
    let child = Some(child);
    if let Some(index) = child_index(&nodes, child_id, child) {
        let (previous, next) = neighbours(&nodes, index, 1);
        splice_child(parent, &nodes, index, None, false);
        super::mutation_observer::removed(vm, parent, child_value, &previous, &next, moving);
    }
    if let Some(index) = child_index(&elements, child_id, child) {
        splice_child(parent, &elements, index, None, true);
    }
}

fn js_detach_from_old_parent(vm: &mut Vm, child: &JsValue) {
    let child_id = extract_node_id(child);
    let link = child.get_property("parentNode");
    // Rust property reads don't invoke the lazy parentNode getter. Resolve
    // through the wrapper cache so a move updates the actual live collection.
    let id = if link.is_undefined() {
        read_parent_id(vm, child_id)
    } else {
        extract_node_id(&link)
    };
    if (link.is_undefined() || link.is_null()) && id == -9999 {
        // A fresh node has neither a parent nor links to clear.
        return;
    }
    let parent = get_bridge(vm)
        .and_then(|b| b.element_wrappers.get(&id).cloned())
        // A detached parent that no script has seen yet has no wrapper.
        .unwrap_or_else(|| if id >= 0 || link.is_undefined() { make_element(vm, id) } else { link });
    if !parent.is_null() && !parent.is_undefined() {
        ensure_children(vm, &parent);
        js_remove_child(vm, &parent, child_id, child, true);
        slots::children_changed(vm, &parent);
    }
    clear_js_parent_links(child);
}

/// The nodes before and after `count` nodes from `index` on.
fn neighbours(nodes: &JsValue, index: usize, count: usize) -> (JsValue, JsValue) {
    let JsValue::Array(nodes) = nodes else { return (JsValue::Null, JsValue::Null) };
    let nodes = nodes.borrow();
    let node = |at: Option<usize>| at.and_then(|at| nodes.elements.get(&at)).cloned().unwrap_or(JsValue::Null);
    (node(index.checked_sub(1)), node(Some(index + count)))
}

fn js_append_child(vm: &mut Vm, parent: &JsValue, child: JsValue) {
    js_insert_before(vm, parent, child, &JsValue::Null);
}

fn js_prepend_child(vm: &mut Vm, parent: &JsValue, child: JsValue) {
    ensure_children(vm, parent);
    let first = parent.get_property("firstChild");
    js_insert_before(vm, parent, child, &first);
}

pub(super) fn js_insert_before(vm: &mut Vm, parent: &JsValue, child: JsValue, ref_child: &JsValue) {
    let ref_id = extract_node_id(ref_child);
    let id = extract_node_id(&child);
    if id != -9999 && (id == ref_id || id == extract_node_id(parent)) {
        return;
    }
    js_detach_from_old_parent(vm, &child);
    ensure_children(vm, parent);
    let (nodes, elements) = js_children(parent);
    let JsValue::Array(arr) = &nodes else { return };
    let index = if ref_id == -9999 {
        None
    } else {
        child_index(&nodes, ref_id, Some(ref_child))
    }
    .unwrap_or_else(|| arr.borrow().length);
    let child_is_element = is_element(&child);
    if let JsValue::Object(obj) = &child {
        let mut obj = obj.borrow_mut();
        // All of them get their values below.
        if let Some(bridge) = get_bridge(vm).filter(|_| !obj.properties.contains_key("parentElement")) {
            let names = ["parentNode", "parentElement", "previousSibling", "nextSibling", "previousElementSibling", "nextElementSibling"];
            let count = if child_is_element && matches!(elements, JsValue::Array(_)) { 6 } else { 4 };
            bridge.element_wrappers.add_links(&mut obj, &names[..count]);
        }
        set_js_parent(&mut obj, parent);
    }
    if child_is_element {
        if let JsValue::Array(elems) = &elements {
            let count = elems.borrow().length;
            // It goes before the next element.
            let next = arr.borrow().elements.range(index..).map(|(_, c)| c).find(|c| is_element(c)).cloned();
            let position = next
                .and_then(|next| child_index(&elements, extract_node_id(&next), Some(&next)))
                .unwrap_or(count);
            splice_child(parent, &elements, position.min(count), Some(&child), true);
        }
    }
    let (previous, next) = neighbours(&nodes, index, 0);
    splice_child(parent, &nodes, index, Some(&child), false);
    super::mutation_observer::inserted(vm, parent, &child, &previous, &next);
    if let JsValue::Object(obj) = &child {
        if obj.borrow().properties.contains_key("__freshScript") {
            prepare_script(vm, parent, &child);
            return;
        }
        // An empty frame has loaded its document at once (HTML, 4.8.5).
        let empty = |name: &str| obj.borrow().properties.get(name).is_some_and(|property| {
            matches!(&property.value, JsValue::String(text) if text.is_empty())
        });
        if empty("_src") && empty("_srcdoc") && vm.get_property_invoking_getter(&child, "isConnected").to_boolean() {
            let frame = child.clone();
            iframe_fire_load_event(vm, frame);
        }
    }
    prepare_filled_script(vm, parent);
    start_waiting_scripts(vm);
}

/// An empty script in the document starts when it gets its text.
fn prepare_filled_script(vm: &mut Vm, script: &JsValue) {
    if matches!(script, JsValue::Object(object) if object.borrow().properties.contains_key("__freshScript")) {
        let parent = live_parent(vm, script);
        if parent.is_object() {
            prepare_script(vm, &parent, script);
        }
    }
}

/// Let a script start as soon as it is in the document.
pub(super) fn mark_fresh_script(vm: &mut Vm, script: &JsValue) {
    script.set_hidden_property("__freshScript".into(), JsValue::Bool(true));
    script.set_hidden_property("__forceAsync".into(), JsValue::Bool(true));
    let id = extract_node_id(script);
    if let Some(bridge) = get_bridge(vm) {
        let waiting = &mut bridge.element_wrappers.waiting_scripts;
        if waiting.len() >= MAX_WAITING_SCRIPTS {
            waiting.remove(0);
        }
        waiting.push(id);
    }
}

/// Pages can create scripts and never insert them.
const MAX_WAITING_SCRIPTS: usize = 256;

/// Scripts of a template have not started, so their copies run on insertion.
pub(super) fn mark_template_scripts(vm: &mut Vm, fragment: &JsValue) {
    let mut pending: Vec<i64> = fragment_children(fragment).unwrap_or_default().iter().rev().map(extract_node_id).collect();
    while let Some(id) = pending.pop() {
        if read_tag_name(vm, id).eq_ignore_ascii_case("script") {
            let script = make_element(vm, id);
            mark_fresh_script(vm, &script);
        } else {
            pending.extend(read_all_child_ids(vm, id).into_iter().rev());
        }
    }
}

/// Start the scripts that came into the document inside a larger tree.
fn start_waiting_scripts(vm: &mut Vm) {
    let Some(bridge) = get_bridge(vm) else { return };
    if bridge.element_wrappers.waiting_scripts.is_empty() {
        return;
    }
    for id in bridge.element_wrappers.waiting_scripts.clone() {
        let Some(script) = get_bridge(vm).and_then(|b| b.element_wrappers.get(&id).cloned()) else { continue };
        let parent = live_parent(vm, &script);
        if parent.is_object() {
            prepare_script(vm, &parent, &script);
        }
    }
}

/// A script inserted without a source remains eligible until src is set.
/// Reuse the insertion path so a detached or already started script stays inert.
fn prepare_connected_script(vm: &mut Vm) {
    let script = vm.current_this.clone();
    if script.get_property("__freshScript").to_boolean() {
        let parent = script.get_property("parentNode");
        prepare_script(vm, &parent, &script);
    }
}

/// Start a script if it is in the document (HTML §4.12.1.1).
/// A connected classic inline script runs before appendChild/insertBefore
/// returns. Its currentScript and exception scope are distinct from those
/// of the script making the insertion.
fn prepare_script(vm: &mut Vm, parent: &JsValue, script: &JsValue) {
    if !script.get_property("__freshScript").to_boolean() {
        return;
    }
    let mut ancestor = parent.clone();
    let mut connected = false;
    for _ in 0..128 {
        let id = extract_node_id(&ancestor);
        if id == -9999 {
            break;
        }
        if let Some(index) = get_bridge(vm).and_then(|b| b.resolve_node_id(id)) {
            let Some(bridge) = get_bridge(vm) else {
                break;
            };
            let dom = bridge.dom();
            let mut cursor = Some(index);
            for _ in 0..dom.nodes.len() {
                let Some(i) = cursor else {
                    break;
                };
                if i == 0 {
                    connected = true;
                    break;
                }
                cursor = dom.nodes.get(i).and_then(|node| node.parent);
            }
            break;
        }
        ancestor = shadow_including_parent(vm, &ancestor);
    }
    if !connected {
        return;
    }
    let id = extract_node_id(script);
    if let Some(bridge) = get_bridge(vm) {
        bridge.element_wrappers.waiting_scripts.retain(|&waiting| waiting != id);
    }
    // A connected node can have pending mutations not yet reflected in
    // the committed DOM. Include them when checking the script's policy.
    let attrs = node_attributes(vm, id);
    let attr = |name: &str| {
        attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| JsValue::String(v.clone().into()))
            .unwrap_or(JsValue::Null)
    };
    let mut kind = script.get_property("__dom_prop_type");
    if kind.is_undefined() {
        kind = attr("type");
    }
    let module = kind.to_js_string().trim_ascii().eq_ignore_ascii_case("module");
    if !module && (!attr("nomodule").is_null() || script.get_property("noModule").to_boolean()) {
        return;
    }
    if let (false, JsValue::String(mime)) = (module, kind) {
        let mime = mime.trim_ascii();
        if !mime.is_empty() && !super::javascript_mime_essence(mime) {
            return;
        }
    }
    let mut source = script.get_property("__dom_prop_src");
    if source.is_undefined() {
        source = attr("src");
    }
    if let JsValue::String(url) = source {
        // An external script is a separate task, never an inline fallback.
        // Capture the source now. Moving the node must not execute it twice.
        let requires_integrity = !attr("integrity").is_null()
            || script.get_property("integrity").to_boolean();
        let credentials = script.get_property("crossOrigin").to_js_string()
            .eq_ignore_ascii_case("use-credentials")
            || attr("crossorigin").to_js_string()
                .eq_ignore_ascii_case("use-credentials");
        script.delete_property("__freshScript");
        if module {
            let url = url.trim();
            if requires_integrity || url.is_empty() {
                super::webapi::modules::fail(vm, script);
            } else {
                let address = super::http::resolve_request_url(vm, url);
                super::webapi::modules::start(vm, script, &address, None);
            }
            return;
        }
        let mut args = if credentials || url.trim().is_empty() {
            Vec::new()
        } else {
            alloc::vec![JsValue::String(url)]
        };
        // document.write: the next script of the page waits for this one.
        if script.get_property("__written").to_boolean() {
            let saved = core::mem::replace(&mut vm.current_this, script.clone());
            load_external_script(vm, &args);
            vm.current_this = saved;
            return;
        }
        // Start fetching at insertion. A slow script must not occupy the
        // document worker while it waits for DNS, TLS or the response body.
        if let Some(queue) = super::xhr_async::queue(vm) {
            let ordered = !script.get_property("__forceAsync").to_boolean() && attr("async").is_null();
            let target = super::xhr_async::Target::Script { script: script.clone(), ordered };
            let request = args.first().and_then(|url| prepare_external_script(vm, script, url));
            if queue.submit(target, request) {
                return;
            }
            // Report saturation asynchronously without retrying on the VM.
            args.clear();
        }
        if let Some(bridge) = get_bridge(vm) {
            let id = bridge.next_timer_id;
            bridge.next_timer_id += 1;
            push_pending_timer(&mut bridge.timers, PendingTimer {
                id,
                callback: native_fn("__external_script", load_external_script),
                this_arg: script.clone(),
                args,
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            });
        }
        return;
    }
    let mut text = String::new();
    for key in ["text", "textContent", "innerText", "innerHTML"] {
        if let JsValue::String(source) = script.get_property(&reflected_storage_name(key)) {
            text = source.into();
            break;
        }
    }
    if text.is_empty() {
        for node in read_all_child_ids(vm, id) {
            if read_tag_name(vm, node) == "#text" {
                text.push_str(&read_text_content(vm, node));
            }
        }
    }
    if text.is_empty() {
        return;
    }
    script.delete_property("__freshScript");
    if module {
        let base = super::http::resolve_request_url(vm, "");
        // Every inline module is one of its own, even with the same text.
        let address = alloc::format!("{base}#inline{id}");
        super::webapi::modules::start(vm, script, &address, Some(text));
        return;
    }
    execute_classic_script(vm, script, Prepared::later(&text));
}

/// Where a script element got its text from, empty if it is its own.
pub(super) fn script_address(vm: &mut Vm, script: &JsValue) -> String {
    match vm.get_property_invoking_getter(script, "src") {
        JsValue::String(address) => address.into(),
        _ => String::new(),
    }
}

fn execute_classic_script(vm: &mut Vm, script: &JsValue, source: Prepared) {
    let doc = vm.get_global("document");
    let previous = doc.get_property("currentScript");
    // The document does not tell what happens inside shadow trees.
    let mut root = script.clone();
    for _ in 0..4096 {
        let above = live_parent(vm, &root);
        if !above.is_object() {
            break;
        }
        root = above;
    }
    let shown = if root.get_property("__shadowHost").is_object() { JsValue::Null } else { script.clone() };
    doc.set_property("currentScript".into(), shown);
    let address = script_address(vm, script);
    let outer = libjs::vm::modules::enter_script(vm, &address, source.text());
    let result = libjs::vm::builtins::run_prepared_script(vm, source);
    libjs::vm::modules::leave_script(vm, outer);
    doc.set_property("currentScript".into(), previous);
    if let Err(message) = result {
        anyos_std::println!("[js] inserted script: {}", message);
    }
}

fn prepare_external_script(vm: &mut Vm, script: &JsValue, url: &JsValue) -> Option<super::http::Prepared> {
    get_bridge(vm)?.http_get.as_ref()?.request?;
    // Without the attribute a script from elsewhere runs unseen by the page.
    let cors = !reflected_attribute(vm, script, "crossOrigin", "crossorigin").is_null();
    prepare_classic_script(vm, url, cors)
}

/// Fetch a script while the caller waits, as `importScripts` does.
pub(super) fn fetch_classic_script(vm: &mut Vm, url: &JsValue) -> Option<Prepared> {
    let reply = prepare_classic_script(vm, url, false)?.run()?;
    let response = reply.response;
    ((200..300).contains(&response.status) && runs_as_script(&response.headers))
        .then(|| reply.script.unwrap_or_else(|| Prepared::later(&String::from_utf8_lossy(&response.body))))
}

fn prepare_classic_script(vm: &mut Vm, url: &JsValue, cors: bool) -> Option<super::http::Prepared> {
    let headers = JsValue::new_object();
    headers.set_property("Accept".into(), JsValue::String("text/javascript, application/javascript".into()));
    super::http::prepare_request(vm, super::http::RequestOptions {
        needs_response_headers: true,
        method: String::from("GET"),
        url: url.to_js_string(),
        headers: &headers,
        body: Default::default(),
        mode: if cors { "cors" } else { "no-cors" },
        include_credentials: false,
        omit_credentials: true,
        allow_cache: false,
        redirect: super::http::Redirect::Follow,
        destination: super::Destination::Script,
    })
}

/// The content attribute, or what a script stored in the property. Null if
/// neither is set.
fn reflected_attribute(vm: &mut Vm, element: &JsValue, property: &str, attribute: &str) -> JsValue {
    let stored = element.get_property(&reflected_storage_name(property));
    if !stored.is_undefined() {
        return stored;
    }
    let own = element.get_property(property);
    if !own.is_undefined() && !own.is_null() && !own.is_function() {
        let text = own.to_js_string();
        if !text.is_empty() {
            return JsValue::String(text.into());
        }
    }
    let saved = core::mem::replace(&mut vm.current_this, element.clone());
    let value = el_get_attribute(vm, &[JsValue::String(attribute.into())]);
    vm.current_this = saved;
    value
}

fn load_external_script(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let script = vm.current_this.clone();
    let reply = args.first().and_then(|url| prepare_external_script(vm, &script, url)?.run());
    complete_external_script(vm, script, reply)
}

/// https://fetch.spec.whatwg.org/#should-response-to-request-be-blocked-due-to-mime-type?
/// and the check for `nosniff`. Classic scripts run with any other type.
fn runs_as_script(headers: &[(String, String)]) -> bool {
    let field = |name: &str| headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str());
    let mime = field("content-type").and_then(|value| value.split(';').next()).unwrap_or("").trim_ascii().to_ascii_lowercase();
    if field("x-content-type-options").is_some_and(|value| {
        value.split(',').next().is_some_and(|first| first.trim().eq_ignore_ascii_case("nosniff"))
    }) {
        return super::javascript_mime_essence(&mime);
    }
    !(["audio/", "image/", "video/"].iter().any(|kind| mime.starts_with(kind)) || mime == "text/csv")
}

pub(super) fn complete_external_script(vm: &mut Vm, script: JsValue, reply: Option<super::http::Reply>) -> JsValue {
    let saved = core::mem::replace(&mut vm.current_this, script.clone());
    let integrity = reflected_attribute(vm, &script, "integrity", "integrity");
    let integrity = if integrity.is_null() { String::new() } else { integrity.to_js_string() };
    let source = reply.and_then(|reply| {
        let kind = reply.kind;
        let response = reply.response;
        ((200..300).contains(&response.status)
            && runs_as_script(&response.headers)
            && super::webapi::integrity_matches(&integrity, &response.body, kind != "opaque"))
            .then(|| reply.script.unwrap_or_else(|| Prepared::later(&String::from_utf8_lossy(&response.body))))
    });
    let event = if let Some(source) = source {
        execute_classic_script(vm, &script, source);
        "load"
    } else {
        "error"
    };
    vm.current_this = saved;
    script_done(vm, script, event);
    JsValue::Undefined
}

/// Tell the page that a script has run or could not be loaded.
pub(super) fn script_done(vm: &mut Vm, script: JsValue, event: &str) {
    let saved = vm.current_this.clone();
    let id = super::event_listener_node_key(extract_node_id(&script));
    let evt = super::build_event_object(vm, event, &super::EventData::None, script.clone(), false, false);
    vm.current_this = script;
    dispatch_synthetic_event(vm, id, event, Some(evt));
    vm.current_this = saved;
}

fn js_replace_children(vm: &mut Vm, parent: &JsValue, new_children: &[JsValue]) {
    ensure_children(vm, parent);
    let (nodes, elements) = js_children(parent);
    let _group = super::mutation_observer::group(vm);
    if let JsValue::Array(arr) = &nodes {
        let before: Vec<JsValue> = arr.borrow().elements.values().cloned().collect();
        for child in &before {
            clear_js_parent_links(child);
        }
        super::mutation_observer::cleared(vm, parent, &before);
    }
    for array in [nodes, elements] {
        if let JsValue::Array(arr) = array {
            arr.borrow_mut().clear();
        }
    }
    for key in [
        "firstChild",
        "lastChild",
        "firstElementChild",
        "lastElementChild",
    ] {
        link(parent, key, JsValue::Null);
    }
    link(parent, "childElementCount", JsValue::Number(0.0));
    for child in new_children {
        js_append_child(vm, parent, child.clone());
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
mod external_script_tests {
    use crate::{html, js::{JsRuntime, ScriptRequest, ScriptResponse}};

    #[test]
    fn script_async_preserves_forced_and_reflected_states() {
        let dom = html::parse("<html><head><script id='parsed'>void 0</script></head></html>");
        let mut rt = JsRuntime::new();
        rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            var d = document.createElement('script');
            var p = document.getElementById('parsed');
            var states = ['async' in HTMLScriptElement.prototype, p.async, d.async, d.hasAttribute('async')];
            d.removeAttribute('async');
            states.push(d.async);
            d.setAttribute('ASYNC', 'false');
            states.push(d.async);
            d.removeAttribute('async');
            states.push(d.async);
            d.async = 1;
            states.push(d.getAttribute('async') === '');
            d.async = 0;
            states.push(d.async, d.hasAttribute('async'));
            var e = document.createElement('script');
            e.async = false;
            states.push(e.async);
        "#)]);
        assert_eq!(rt.eval_with_dom("states.join(',')", &dom).to_js_string(),
                   "true,false,true,false,true,true,false,true,false,false,false");
    }

    #[test]
    fn scripts_start_when_an_empty_one_gets_its_text() {
        let mut page = crate::WebView::new_headless(300, 200);
        page.set_html_no_js("<body><p>x</p></body>");
        page.execute_js(&[String::from(r#"
            window.seen = [];
            const empty = () => document.body.appendChild(document.createElement('script'));
            empty().textContent = 'seen.push("text")';
            empty().append('seen.push("child")');
            empty().text = 'seen.push("attribute")';
            const once = empty(); once.textContent = 'seen.push("once")'; once.textContent = 'seen.push("twice")';
            document.createElement('script').textContent = 'seen.push("detached")';
            const spaced = document.createElementNS('http://www.w3.org/1999/xhtml', 'script');
            spaced.textContent = 'seen.push("namespace")'; document.body.append(spaced);
            const other = document.createElementNS('urn:x', 'script');
            other.textContent = 'seen.push("foreign")'; document.body.append(other);
            console.log(seen.join(), spaced instanceof HTMLScriptElement, spaced.namespaceURI, other.namespaceURI);
        "#)]);
        assert_eq!(page.js_console().join(" "), "text,child,attribute,once,namespace true http://www.w3.org/1999/xhtml urn:x");
    }

    #[test]
    fn inserted_scripts_do_not_block_timers_and_respect_explicit_order() {
        use crate::js::XhrJob;
        use core::cell::RefCell;
        std::thread_local! {
            static WORK: RefCell<Vec<XhrJob>> = const { RefCell::new(Vec::new()) };
        }
        let mut dom = html::parse("<html><head></head><body></body></html>");
        let mut rt = JsRuntime::new();
        let url = "https://example.test/";
        rt.set_script_transport(url, |req| {
            let code = if req.url.ends_with("one.js") {
                "window.log += document.currentScript === one ? '1' : '?'"
            } else if req.url.ends_with("two.js") {
                "window.log += '2'"
            } else {
                "window.log += '3'"
            };
            let mime = if req.url.ends_with("bad.js") { "text/html" } else { "text/javascript" };
            Some(ScriptResponse {
                status: 200,
                headers: vec![("Content-Type".into(), mime.into()), ("X-Content-Type-Options".into(), "nosniff".into())],
                body: code.into(),
                ..Default::default()
            })
        });
        rt.set_xhr_worker(|job| WORK.with(|q| q.borrow_mut().push(job)));
        rt.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "";
            function attach(src, ordered) {
                var s = document.createElement('script');
                if (ordered) s.async = false;
                s.src = src;
                s.onload = function() { window.log += 'L' };
                s.onerror = function() { window.log += 'E' };
                document.head.appendChild(s);
                return s;
            }
            var one = attach('/one.js', true);
            attach('/two.js', true);
            attach('/three.js', false);
            attach('/bad.js', false);
            setTimeout(() => window.log += 'T', 0);
        "#)]);
        rt.apply_mutations(&mut dom);
        rt.tick_with_budget(&dom, 16, 10);
        assert_eq!(rt.eval_with_dom("log", &dom).to_js_string(), "T");
        let mut jobs = WORK.with(|q| core::mem::take(&mut *q.borrow_mut()));
        assert_eq!(jobs.len(), 4);
        jobs.remove(1).run();
        jobs.remove(1).run();
        rt.tick_with_budget(&dom, 16, 10);
        assert_eq!(rt.eval_with_dom("log", &dom).to_js_string(), "T3L");
        jobs.remove(0).run();
        jobs.remove(0).run();
        rt.tick_with_budget(&dom, 16, 10);
        rt.tick_with_budget(&dom, 16, 10);
        assert_eq!(rt.eval_with_dom("log", &dom).to_js_string(), "T3L1L2LE");
        assert!(rt.eval_with_dom("document.currentScript === null", &dom).to_boolean());
    }

    #[test]
    fn connected_scripts_start_when_their_first_source_is_set() {
        let mut dom = html::parse("<html><head></head><body></body></html>");
        let mut runtime = JsRuntime::new();
        let url = "https://example.test/";
        runtime.set_script_transport(url, |req| {
            assert!(["/ok.js", "/bad.js", "/protected.js"].iter().any(|name| req.url.ends_with(name)));
            let mime = if req.url.ends_with("/bad.js") {
                "text/html"
            } else {
                "application/x-javascript; charset=utf-8"
            };
            Some(ScriptResponse {
                status: 200,
                headers: vec![("Content-Type".into(), mime.into()), ("X-Content-Type-Options".into(), "nosniff".into())],
                body: "window.log += 'B'".into(),
                ..Default::default()
            })
        });
        runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "A";
            function script() {
                const s = document.createElement('script');
                s.addEventListener('load', () => window.log += 'L');
                s.onerror = () => window.log += 'E';
                document.head.appendChild(s);
                return s;
            }
            var good = script(), bad = script(), integrity = script();
        "#)]);
        runtime.apply_mutations(&mut dom);
        runtime.eval_with_dom(r#"
            good.src = '/ok.js';
            good.src = '/repeat.js';
            bad.setAttribute('src', '/bad.js');
            integrity.setAttribute('integrity', 'sha256-AAAA');
            integrity.src = '/protected.js';
        "#, &dom);
        runtime.apply_mutations(&mut dom);
        assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "A");
        runtime.tick_with_budget(&dom, 1, 10);
        assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "ABLEE");
    }

    #[test]
    fn scripts_run_inside_inserted_trees_and_copies_of_templates() {
        let mut dom = html::parse(r#"<body><template id=t><p><script>log += 'T'</script></p></template>
            <script id=old type=none>log += 'x'</script></body>"#);
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.log = '';
            const inline = text => { const s = document.createElement('script'); s.text = text; return s };
            const box = document.createElement('div');
            box.append(inline("log += 'A'"), inline("log += document.currentScript.parentNode === box ? 'B' : '?'"));
            log += '-';
            document.body.append(box);
            document.body.append(box);
            log += '|';
            const t = document.getElementById('t');
            document.body.append(document.importNode(t.content, true));
            document.body.append(t.content.cloneNode(true));
            document.body.append(t.content.querySelector('script').cloneNode(true));
            log += '|';
            const made = document.createElement('template');
            made.innerHTML = "<div><script>log += 'M'<\/script></div>";
            document.body.append(document.importNode(made.content, true));
            document.body.append(document.createRange().createContextualFragment("<script>log += 'R'<\/script>"));
            log += '|';
            const inert = document.createElement('div');
            inert.innerHTML = "<script>log += '?'<\/script>";
            document.body.append(inert, inert.firstChild.cloneNode(true));
            document.body.append(box.firstChild.cloneNode(true));
        "#)]);
        runtime.apply_mutations(&mut dom);
        assert_eq!(runtime.eval_with_dom("log", &dom).to_js_string(), "-AB|TTT|MR|");
    }

    #[test]
    fn inserted_module_scripts_load_their_imports_and_report_the_result() {
        let mut dom = html::parse("<html><head></head><body><b></b></body></html>");
        let mut runtime = JsRuntime::new();
        let url = "https://example.test/dir/page";
        runtime.set_script_transport(url, |req| {
            let body = match req.url.rsplit('/').next()? {
                "main.js" => "import { part } from './part.js'; log.push('main' + part + (document.currentScript === null))",
                "part.js" => "export const part = 7;",
                "throws.js" => "log.push('throws'); throw new Error('on purpose')",
                "html.js" => "",
                _ => return Some(ScriptResponse { status: 404, ..Default::default() }),
            };
            let mime = if req.url.ends_with("html.js") { "text/html" } else { "text/javascript" };
            Some(ScriptResponse {
                status: 200,
                headers: vec![("content-type".into(), mime.into())],
                body: body.into(),
                ..Default::default()
            })
        });
        runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = [];
            document.addEventListener('load', e => e.target.id && log.push('capture ' + e.target.id), true);
            const module = (name, src) => {
                const s = document.createElement('script');
                s.type = 'module'; s.id = name;
                if (src) s.src = src; else s.textContent = "import { part } from './part.js'; log.push('inline' + part)";
                s.onload = () => log.push('load ' + name);
                s.onerror = () => log.push('error ' + name);
                return s;
            };
            document.head.appendChild(module('main', 'main.js'));
            document.body.firstChild.replaceWith(module('again', '/dir/main.js'));
            document.head.append(module('gone', '/missing.js'), module('mime', '/html.js'), module('throws', '/throws.js'), module('inline'));
            log.push('sync');
        "#)]);
        runtime.apply_mutations(&mut dom);
        for _ in 0..12 {
            runtime.tick_with_budget(&dom, 16, 10);
        }
        assert_eq!(runtime.eval_with_dom("log[0]", &dom).to_js_string(), "sync");
        assert_eq!(runtime.eval_with_dom("log.sort().join()", &dom).to_js_string(),
            "capture again,capture main,capture throws,error gone,error mime,inline7,load again,load main,load throws,main7true,sync,throws");
    }

    #[test]
    fn foreign_scripts_need_a_permission_only_when_the_page_wants_to_look() {
        let mut dom = html::parse("<html><head></head><body></body></html>");
        let mut runtime = JsRuntime::new();
        let url = "https://example.test/";
        runtime.set_script_transport(url, |req| {
            assert_eq!(req.origin.is_some(), !req.no_cors);
            let field = |name: &str, value: &str| (String::from(name), String::from(value));
            let mut headers = match req.url.rsplit('/').next()? {
                "untyped.js" => vec![],
                "html.js" => vec![field("content-type", "text/html")],
                "sniff.js" => vec![field("content-type", "text/html"), field("x-content-type-options", "nosniff")],
                "image.js" => vec![field("content-type", "image/png")],
                _ => vec![field("content-type", "text/javascript")],
            };
            if req.url.contains("open") {
                headers.push(field("access-control-allow-origin", "*"));
            }
            Some(ScriptResponse { status: 200, headers, body: "ran.push(1)".into(), ..Default::default() })
        });
        runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.ran = []; window.log = [];
            const add = (name, cors, integrity) => {
                const s = document.createElement('script');
                if (cors) s.crossOrigin = 'anonymous';
                if (integrity) s.integrity = integrity;
                s.src = 'https://cdn.test/' + name;
                s.onload = () => log.push('+' + ran.splice(0).length); s.onerror = () => log.push('-' + ran.length);
                document.head.append(s);
            };
            const good = 'sha256-HASH', bad = 'sha256-AAAA';
            add('a.js'); add('untyped.js'); add('html.js'); add('sniff.js'); add('image.js');
            add('a.js', true); add('open.js', true);
            add('open.js', true, bad + ' ' + good); add('open.js', true, bad); add('open.js', false, good);
            add('open.js', true, bad + ' sha999-x sha512-AAAA'); add('a.js', false, 'nonsense');
            fetch('https://cdn.test/a.js', {mode: 'no-cors'}).then(r => r.text()).then(t => window.seen = [t]);
        "#).replace("HASH", &crate::js::websocket::base64_encode(&crate::js::webapi::sha256_of(b"ran.push(1)")))]);
        runtime.apply_mutations(&mut dom);
        for _ in 0..12 {
            runtime.tick_with_budget(&dom, 16, 10);
        }
        assert_eq!(runtime.eval_with_dom("log.join()", &dom).to_js_string(), "+1,+1,+1,-0,-0,-0,+1,+1,-0,-0,-0,+1");
        assert_eq!(runtime.eval_with_dom("JSON.stringify(seen)", &dom).to_js_string(), r#"[""]"#);
    }

    #[test]
    fn head_inner_html_replacement_is_queryable_before_commit() {
        let mut dom = html::parse("<html><head><link rel=icon href='old'></head><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "http://example.test/", &[String::from(r#"
            const old = document.querySelector('link');
            document.head.innerHTML += '<meta name="viewport">';
            const link = document.querySelector("link[rel~='icon']");
            link.setAttribute('href', 'new');
            globalThis.replaced = link !== old && link === document.head.firstChild &&
                document.head.lastChild.getAttribute('name') === 'viewport';
        "#)]);
        assert!(runtime.eval_with_dom("replaced", &dom).to_boolean());
        runtime.apply_mutations(&mut dom);
        assert!(runtime.eval_with_dom("document.querySelector('link') === link && link.getAttribute('href') === 'new'", &dom).to_boolean());
    }

    #[test]
    fn inserted_scripts_run_once_on_a_later_turn_with_response_checks() {
        let mut dom = html::parse("<html><head></head><body></body></html>");
        let mut runtime = JsRuntime::new();
        let url = "https://example.test/";
        runtime.set_script_transport(url, |req: &ScriptRequest| {
            assert_eq!(req.method, "GET");
            let mime = if req.url.ends_with("bad.js") { "text/html" } else { "text/javascript; charset=utf-8" };
            Some(ScriptResponse {
                status: 200,
                headers: vec![("content-type".into(), mime.into()), ("x-content-type-options".into(), "nosniff".into())],
                body: "window.log += document.currentScript === active ? 'B' : 'unexpected'".into(),
                ..Default::default()
            })
        });
        runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "";
            function attach(url, sri, cors) {
                const node = document.createElement('script');
                node.src = url;
                if (sri) node.integrity = 'sha384-AAAA';
                if (cors) node.crossOrigin = 'anonymous';
                node.text = "window.log += 'inline'";
                node.onload = () => window.log += 'C';
                node.onerror = () => window.log += 'E';
                document.head.appendChild(node);
                document.head.appendChild(node);
                return node;
            }
            var active = attach('/good.js', false);
            attach('/bad.js', false);
            attach('https://elsewhere.test/other.js', false, true);
            attach('/integrity.js', true);
            document.body.innerHTML = '<script src="/inert.js"></script>';
            window.log += 'A';
        "#)]);
        runtime.apply_mutations(&mut dom);
        assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "A");
        runtime.tick_with_budget(&dom, 1, 10);
        assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "ABCEEE");
        assert!(runtime.eval_with_dom("document.currentScript === null", &dom).to_boolean());
    }
}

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
