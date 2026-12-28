//! Inserting, replacing and removing nodes (DOM §4.2.6 and §4.2.7, DOM Parsing §4).

use super::*;

// Custom elements may inspect or move their siblings during connection.
// Complete the native links first, then deliver reactions in tree order.
pub(super) fn connect_fragment(vm: &mut Vm, parent: &JsValue, children: &[JsValue]) {
    for child in children {
        if live_parent(vm, child).strict_eq(parent) {
            components::inserted(vm, parent, extract_node_id(child));
        }
    }
}

pub(in crate::js) fn el_append_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if crate::js::document::is_loose_fragment(&vm.current_this) {
        return crate::js::document::frag_append_child(vm, args);
    }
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
        let group = crate::js::mutation_observer::group(vm);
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

pub(super) fn el_remove_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if crate::js::document::is_loose_fragment(&vm.current_this) {
        return crate::js::document::frag_remove_child(vm, args);
    }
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

pub(super) fn el_insert_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if crate::js::document::is_loose_fragment(&vm.current_this) {
        return crate::js::document::frag_insert_before(vm, args);
    }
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
        let group = crate::js::mutation_observer::group(vm);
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

pub(super) fn el_replace_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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
    let group = crate::js::mutation_observer::group(vm);
    js_insert_before(vm, &parent, new_node, &old_node);
    js_remove_child(vm, &parent, old_id, &old_node, false);
    drop(group);
    clear_js_parent_links(&old_node);
    components::removed(vm, &old_node);
    components::inserted(vm, &parent, new_id);
    old_node
}

pub(super) fn el_clone_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if crate::js::document::is_loose_fragment(&vm.current_this) {
        return components::fragment_clone(vm, args);
    }
    let nid = this_node_id(vm);
    let source = vm.current_this.clone();
    let copy = components::clone_tree(vm, nid, args.first().is_some_and(JsValue::to_boolean));
    parsed::remember(vm, &copy, &source);
    copy
}

pub(super) fn el_prepend(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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
    let group = crate::js::mutation_observer::group(vm);
    insert_nodes(vm, &parent, &children, &reference);
    drop(group);
    for child in &children {
        components::inserted(vm, &parent, extract_node_id(child));
    }
    JsValue::Undefined
}

/// The nodes with the children of fragments in their place.
pub(super) fn expanded(nodes: &[JsValue]) -> Vec<JsValue> {
    nodes.iter().flat_map(|node| fragment_children(node).unwrap_or_else(|| alloc::vec![node.clone()])).collect()
}

/// Put nodes before `reference`, or at the end, now and at the next commit.
pub(super) fn insert_nodes(vm: &mut Vm, parent: &JsValue, children: &[JsValue], reference: &JsValue) {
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
pub(super) fn text_nodes(vm: &mut Vm, args: &[JsValue]) -> Vec<JsValue> {
    args.iter()
        .map(|arg| match arg {
            JsValue::Object(node) if node.borrow().properties.get("__nodeId").is_some()
                || !arg.get_property("nodeType").is_undefined() => arg.clone(),
            text => crate::js::document::doc_create_text_node(vm, core::slice::from_ref(text)),
        })
        .collect()
}

pub(super) fn el_append(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let args = &text_nodes(vm, args)[..];
    if placement::refused(vm, &vm.current_this.clone(), args) {
        return JsValue::Undefined;
    }
    ensure_children(vm, &vm.current_this.clone());
    frame_dom::adopt(vm, args);
    let parent_id = this_node_id(vm);
    let parent_js = vm.current_this.clone();
    let _group = crate::js::mutation_observer::group(vm);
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

pub(super) fn el_replace_children(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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

pub(super) fn el_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    insert_siblings(vm, args, false, false)
}

pub(super) fn el_after(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    insert_siblings(vm, args, true, false)
}

pub(super) fn el_replace_with(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    insert_siblings(vm, args, false, true)
}

/// The reference node may have moved earlier in this turn. Use the same
/// parent and sibling for the live operation and its later layout commit.
pub(super) fn insert_siblings(vm: &mut Vm, args: &[JsValue], after: bool, replace: bool) -> JsValue {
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
        crate::js::document::change_fragment(vm, &parent, &children, &reference, (replace && !keep_source).then_some(source));
        return JsValue::Undefined;
    }
    let group = crate::js::mutation_observer::group(vm);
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
pub(super) fn unknown_position(vm: &mut Vm, position: &str) -> bool {
    let unknown = !matches!(position, "beforebegin" | "afterbegin" | "beforeend" | "afterend");
    if unknown {
        crate::js::window::exception::throw(vm, "SyntaxError", &alloc::format!("'{position}' is no place to insert at."));
    }
    unknown
}

pub(super) fn el_insert_adjacent_html(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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

pub(super) fn el_insert_adjacent_element(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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

pub(super) fn el_insert_adjacent_text(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Create a text node and use insertAdjacentElement logic.
    let position = arg_string(vm, args, 0);
    let text = arg_string(vm, args, 1);
    if let Some(bridge) = get_bridge(vm) {
        let text_id = bridge.alloc_virtual_id();
        bridge.virtual_nodes.push(crate::js::VirtualNode {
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
