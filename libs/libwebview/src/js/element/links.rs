//! The links between nodes that scripts see before the next layout: parent,
//! children and siblings.

use super::*;

/// Extract first and last child from a children JsValue (array).
pub(super) fn get_first_last(children: &JsValue) -> (JsValue, JsValue) {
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

pub(in crate::js) fn refresh_element_children_metadata(parent: &JsValue) {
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

pub(in crate::js) fn clear_js_parent_links(child: &JsValue) {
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

pub(super) fn set_js_parent(child: &mut JsObject, parent: &JsValue) {
    // A shallow wrapper can still have a getter reading the pre-commit DOM.
    let element = if is_element(parent) { parent.clone() } else { JsValue::Null };
    set_link(child, "parentNode", parent.clone());
    set_link(child, "parentElement", element);
}

/// Record a tree link. Getters inherited from the prototype read the
/// committed DOM until then, and links never show up among script's own keys.
pub(super) fn set_link(node: &mut JsObject, name: &str, value: JsValue) {
    match node.properties.get_mut(name) {
        Some(link) if !link.is_accessor() => link.value = value,
        _ => {
            node.properties.insert(name.into(), Property::hidden(value));
            node.invalidate_shape();
        }
    }
}

pub(super) fn link(node: &JsValue, name: &str, value: JsValue) {
    if let JsValue::Object(node) = node {
        set_link(&mut node.borrow_mut(), name, value);
    }
}

pub(super) fn is_element(child: &JsValue) -> bool {
    child.get_property("nodeType").to_number() == 1.0
}

pub(super) fn js_children(parent: &JsValue) -> (JsValue, JsValue) {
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
pub(super) fn child_index(array: &JsValue, id: i64, node: Option<&JsValue>) -> Option<usize> {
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
pub(super) fn splice_child(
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

/// Reconsider a cleared selection only when an option enters or leaves the
/// list. This runs before script reactions, including for moves and fragments.
fn options_changed(vm: &mut Vm, parent: &JsValue, child: &JsValue) {
    let JsValue::String(tag) = parent.get_property("tagName") else { return };
    let select = match tag.as_str() {
        "SELECT" => parent.clone(),
        "OPTGROUP" => {
            let owner = live_parent(vm, parent);
            if !matches!(owner.get_property("tagName"), JsValue::String(t) if t.as_str() == "SELECT") {
                return;
            }
            owner
        }
        _ => return,
    };
    let JsValue::String(kind) = child.get_property("tagName") else { return };
    let group = tag.as_str() == "SELECT" && kind.as_str() == "OPTGROUP";
    if !group && kind.as_str() != "OPTION" {
        return;
    }
    let id = extract_node_id(&select);
    let Some(bridge) = get_bridge(vm) else { return };
    let empty = crate::dom::SELECT_EMPTY;
    let cleared = match bridge.resolve_node_id(id) {
        Some(real) => crate::js::selector::Query::live(bridge, id).pending
            .attr(bridge.dom(), real, empty).is_some(),
        None => bridge.get_virtual(id).is_some_and(|node| node.attrs.iter().any(|(k, _)| k == empty)),
    };
    if !cleared {
        return;
    }
    if group {
        ensure_children(vm, child);
        let JsValue::Array(items) = js_children(child).1 else { return };
        if !items.borrow().elements.values().any(|item| {
            matches!(item.get_property("tagName"), JsValue::String(t) if t.as_str() == "OPTION")
        }) {
            return;
        }
    }
    mark_empty_select(vm, &[select, JsValue::Bool(false)]);
}

pub(in crate::js) fn js_remove_child(vm: &mut Vm, parent: &JsValue, child_id: i64, child: &JsValue, moving: bool) {
    if child_id == -9999 {
        return;
    }
    let (nodes, elements) = js_children(parent);
    let child_value = child;
    let child = Some(child);
    if let Some(index) = child_index(&nodes, child_id, child) {
        let (previous, next) = neighbours(&nodes, index, 1);
        splice_child(parent, &nodes, index, None, false);
        crate::js::mutation_observer::removed(vm, parent, child_value, &previous, &next, moving);
    }
    if let Some(index) = child_index(&elements, child_id, child) {
        splice_child(parent, &elements, index, None, true);
        options_changed(vm, parent, child_value);
    }
}

pub(super) fn js_detach_from_old_parent(vm: &mut Vm, child: &JsValue) {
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
pub(super) fn neighbours(nodes: &JsValue, index: usize, count: usize) -> (JsValue, JsValue) {
    let JsValue::Array(nodes) = nodes else { return (JsValue::Null, JsValue::Null) };
    let nodes = nodes.borrow();
    let node = |at: Option<usize>| at.and_then(|at| nodes.elements.get(&at)).cloned().unwrap_or(JsValue::Null);
    (node(index.checked_sub(1)), node(Some(index + count)))
}

pub(super) fn js_append_child(vm: &mut Vm, parent: &JsValue, child: JsValue) {
    js_insert_before(vm, parent, child, &JsValue::Null);
}

pub(super) fn js_prepend_child(vm: &mut Vm, parent: &JsValue, child: JsValue) {
    ensure_children(vm, parent);
    let first = parent.get_property("firstChild");
    js_insert_before(vm, parent, child, &first);
}

pub(in crate::js) fn js_insert_before(vm: &mut Vm, parent: &JsValue, child: JsValue, ref_child: &JsValue) {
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
    if child_is_element { options_changed(vm, parent, &child); }
    crate::js::mutation_observer::inserted(vm, parent, &child, &previous, &next);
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

pub(super) fn js_replace_children(vm: &mut Vm, parent: &JsValue, new_children: &[JsValue]) {
    ensure_children(vm, parent);
    let (nodes, elements) = js_children(parent);
    let _group = crate::js::mutation_observer::group(vm);
    if let JsValue::Array(arr) = &nodes {
        let before: Vec<JsValue> = arr.borrow().elements.values().cloned().collect();
        for child in &before {
            options_changed(vm, parent, child);
            clear_js_parent_links(child);
        }
        crate::js::mutation_observer::cleared(vm, parent, &before);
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
