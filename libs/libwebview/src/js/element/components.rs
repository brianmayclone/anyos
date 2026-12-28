//! HTML template fragments, custom element upgrades and open shadow roots.
//! A shadow root has an internal layout container. Ordinary document selectors
//! skip that subtree, while root-local queries and painting can traverse it.
use super::super::{document, VirtualNode};
use super::{
    extract_node_id, get_bridge, make_array, make_element, native_fn, read_all_child_ids,
    this_node_id, DomMutation,
};
use crate::dom::NodeType;
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libjs::{JsValue, Vm};

pub(in crate::js) const SHADOW: &str = "\0shadow";

pub(in crate::js) fn import_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(source) = args.first() else {
        return JsValue::Null;
    };
    if source.get_property("nodeType").to_number() == 11.0 {
        return copy_fragment(vm, source, args.get(1).is_some_and(JsValue::to_boolean), false);
    }
    let clone = source.get_property("cloneNode");
    if !matches!(clone, JsValue::Function(_)) {
        return JsValue::Null;
    }
    vm.call_value(&clone, &args[1..], source.clone())
}

pub(in crate::js) fn fragment_clone(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = vm.current_this.clone();
    let inert = source.get_property(INERT).to_boolean();
    copy_fragment(vm, &source, args.first().is_some_and(JsValue::to_boolean), inert)
}

// Template contents are owned by an inert document. Cloning keeps that
// owner while importing into the live document uses its element registry.
pub(super) const INERT: &str = "\0templateContent";

fn copy_fragment(vm: &mut Vm, source: &JsValue, deep: bool, inert: bool) -> JsValue {
    let result = document::doc_create_document_fragment(vm, &[]);
    if inert {
        result.set_hidden_property(INERT.into(), JsValue::Bool(true));
    }
    if deep {
        for id in super::fragment_children(source).unwrap_or_default().iter().map(extract_node_id) {
            let child = copy_tree(vm, id, true, inert);
            if child.is_object() {
                super::js_append_child(vm, &result, child);
            }
        }
    }
    result
}

/// Clone the live tree, including moves made before the next layout commit.
/// Do not reparse the original template string or recurse on page-controlled depth.
pub(super) fn clone_tree(vm: &mut Vm, source: i64, deep: bool) -> JsValue {
    copy_tree(vm, source, deep, false)
}

fn copy_tree(vm: &mut Vm, source: i64, deep: bool, inert: bool) -> JsValue {
    let mut pending = alloc::vec![(source, None, None::<usize>, inert)];
    let mut templates: Vec<(i64, Vec<i64>)> = Vec::new();
    let mut visited = BTreeSet::new();
    let mut root = None;
    let mut custom = Vec::new();
    let mut scripts = Vec::new();
    while let Some((original, parent, content, inert)) = pending.pop() {
        if original == -9999 || !visited.insert(original) {
            continue;
        }
        let tag = super::read_tag_name(vm, original);
        if tag.is_empty() {
            continue;
        }
        let character = matches!(tag.as_str(), "#comment" | "#text");
        let text = if character { String::from(&*super::super::live_text(vm, original)) } else { String::new() };
        let attrs = if character { Vec::new() } else { super::node_attributes(vm, original) };
        let Some(bridge) = get_bridge(vm) else { return JsValue::Null };
        let id = bridge.alloc_virtual_id();
        let create = match tag.as_str() {
            "#text" => DomMutation::CreateTextNode { virtual_id: id, text: text.clone() },
            "#comment" => DomMutation::CreateComment { virtual_id: id, text: text.clone() },
            _ => DomMutation::CreateElement { virtual_id: id, tag: tag.clone() },
        };
        bridge.mutations.push(create);
        for (name, value) in &attrs {
            bridge.mutations.push(DomMutation::SetAttribute {
                node_id: id, name: name.clone(), value: value.clone(),
            });
        }
        let template = tag.eq_ignore_ascii_case("template");
        if tag.contains('-') {
            custom.push((id, tag.clone(), inert));
        }
        // A copy can start only if its original has not (HTML §4.12.1).
        if tag.eq_ignore_ascii_case("script")
            && bridge.element_wrappers.get(&original).is_some_and(|node| node.get_property("__freshScript").to_boolean())
        {
            scripts.push(id);
        }
        bridge.virtual_nodes.push(VirtualNode {
            id, tag, attrs, text_content: text, child_ids: Vec::new(), parent_id: parent,
        });
        if let Some(parent_id) = parent {
            if let Some(v) = bridge.get_virtual_mut(parent_id) {
                v.child_ids.push(id);
            }
            bridge.mutations.push(DomMutation::AppendChild { parent_id, child_id: id });
        } else if let Some(index) = content {
            templates[index].1.push(id);
        } else {
            root = Some(id);
        }
        if deep && template {
            // A live template can contain nodes that are not regular DOM
            // children. Its copied fragment must remain detached and inert.
            let children = content_ids(vm, original);
            let index = templates.len();
            templates.push((id, Vec::new()));
            pending.extend(children.into_iter().rev().map(|n| (n, None, Some(index), true)));
        } else if deep && !character {
            pending.extend(read_all_child_ids(vm, original).into_iter().rev()
                .map(|n| (n, Some(id), None, inert)));
        }
    }
    attach_template_contents(vm, templates);
    for id in scripts {
        let script = make_element(vm, id);
        super::mark_fresh_script(vm, &script);
    }
    for (id, tag, inert) in custom {
        let handle = make_element(vm, id);
        if !inert {
            upgrade(vm, &handle, &tag);
        }
    }
    root.map(|id| make_element(vm, id)).unwrap_or(JsValue::Null)
}

/// The nodes in the content of a template.
pub(super) fn content_ids(vm: &mut Vm, template: i64) -> Vec<i64> {
    let content = make_element(vm, template).get_property("content");
    super::fragment_children(&content).unwrap_or_default().iter().map(extract_node_id).collect()
}

// Build the deepest fragment first so access to a nested template always
// sees its own detached children, including comments and whitespace.
fn attach_template_contents(vm: &mut Vm, templates: Vec<(i64, Vec<i64>)>) {
    for (id, children) in templates.into_iter().rev() {
        let fragment = document::doc_create_document_fragment(vm, &[]);
        fragment.set_hidden_property(INERT.into(), JsValue::Bool(true));
        for child in children {
            let handle = make_element(vm, child);
            super::js_append_child(vm, &fragment, handle);
        }
        super::mark_template_scripts(vm, &fragment);
        make_element(vm, id).set_property("content".into(), fragment);
    }
}

/// Keep template nodes inert. A deep import obtains fresh IDs, listeners and
/// component instances without executing any scripts contained in the markup.
pub(in crate::js) fn parse_template(vm: &mut Vm, source: &str) -> JsValue {
    parse_within(vm, source, crate::dom::Tag::Template)
}

/// Create detached nodes for parsed markup. Returns those without a parent;
/// with `parent`, the first level goes there. Names in XML keep their case.
/// `content` hands over what a node is.
pub(super) fn build(
    vm: &mut Vm,
    dom: &crate::dom::Dom,
    content: &mut dyn FnMut(usize) -> NodeType,
    start: Vec<usize>,
    parent: Option<i64>,
    comments: &mut alloc::collections::BTreeMap<usize, String>,
    xml: bool,
) -> Vec<i64> {
    let Some(bridge) = get_bridge(vm) else {
        return Vec::new();
    };
    let mut pending: Vec<_> = start.into_iter().rev().map(|n| (n, parent, None::<usize>)).collect();
    let mut roots = Vec::new();
    let mut templates: Vec<(i64, Vec<i64>)> = Vec::new();
    while let Some((index, parent, slot)) = pending.pop() {
        let id = bridge.alloc_virtual_id();
        let node = dom.get(index);
        let mut attrs = Vec::new();
        let mut text_content = String::new();
        let tag = match content(index) {
            NodeType::Element { tag, attrs: values } => {
                let name = values.iter().find(|a| a.name == "\x00").map_or(tag.tag_name(), |a| &a.value);
                let name = if xml { String::from(name) } else { name.to_ascii_uppercase() };
                attrs = values.into_iter().map(|a| (a.name, a.value)).collect();
                bridge.mutations.push(DomMutation::CreateElement {
                    virtual_id: id,
                    tag: name.clone(),
                });
                name
            }
            NodeType::Comment(text) => {
                bridge.mutations.push(DomMutation::CreateComment {
                    virtual_id: id,
                    text: text.clone(),
                });
                text_content = text;
                String::from("#comment")
            }
            NodeType::Text(text) => {
                if let Some(comment) = comments.remove(&index) {
                    bridge.mutations.push(DomMutation::CreateComment {
                        virtual_id: id,
                        text: comment.clone(),
                    });
                    text_content = comment;
                    String::from("#comment")
                } else {
                    bridge.mutations.push(DomMutation::CreateTextNode {
                        virtual_id: id,
                        text: text.clone(),
                    });
                    text_content = text;
                    String::from("#text")
                }
            }
        };
        let template = tag.eq_ignore_ascii_case("template");
        bridge.virtual_nodes.push(VirtualNode {
            id,
            tag,
            attrs,
            text_content,
            child_ids: Vec::new(),
            parent_id: parent,
        });
        if let Some(parent_id) = parent {
            if let Some(v) = bridge.get_virtual_mut(parent_id) {
                v.child_ids.push(id);
            }
            bridge.mutations.push(DomMutation::AppendChild {
                parent_id,
                child_id: id,
            });
        } else if let Some(slot) = slot {
            templates[slot].1.push(id);
        } else {
            roots.push(id);
        }
        if template {
            let slot = templates.len();
            templates.push((id, Vec::new()));
            pending.extend(node.children.iter().rev().map(|&n| (n, None, Some(slot))));
        } else {
            pending.extend(node.children.iter().rev().map(|&n| (n, Some(id), None)));
        }
    }
    attach_template_contents(vm, templates);
    roots
}

/// Markup means different things inside a table or SVG than elsewhere.
pub(in crate::js) fn parse_within(vm: &mut Vm, source: &str, context: crate::dom::Tag) -> JsValue {
    let fragment = document::doc_create_document_fragment(vm, &[]);
    // Bind sibling links before insertion. A renderer may save the node
    // after a comment as an end marker while the fragment is still inert.
    for child in parse_nodes(vm, source, context) {
        super::js_append_child(vm, &fragment, child);
    }
    fragment
}

/// The nodes of the markup without a parent, for a caller that inserts them
/// before any script sees them.
pub(super) fn parse_nodes(vm: &mut Vm, source: &str, context: crate::dom::Tag) -> Vec<JsValue> {
    let mut comments = alloc::collections::BTreeMap::new();
    let mut dom = crate::html::parse_template_fragment(source, context, &mut comments);
    let mut kinds: Vec<NodeType> = (0..dom.nodes.len())
        .map(|id| core::mem::replace(&mut dom.nodes[id].node_type, NodeType::Comment(String::new()))).collect();
    let mut take = |id: usize| core::mem::replace(&mut kinds[id], NodeType::Comment(String::new()));
    let roots = build(vm, &dom, &mut take, dom.nodes[0].children.clone(), None, &mut comments, false);
    roots.into_iter().map(|id| make_element(vm, id)).collect()
}

pub(in crate::js) fn query_fragment(vm: &mut Vm, selector: &str, all: bool) -> JsValue {
    // A shadow root has an internal layout node. Query its live DOM, including
    // pending mutations, even for a borrowed DocumentFragment method.
    let Some(query) = super::parse_selector(vm, selector) else { return JsValue::Undefined };
    let mut found = Vec::new();
    if vm.current_this.get_property("__shadowHost").is_object() {
        let id = this_node_id(vm);
        found = super::find_descendants(vm, id, super::ElementQuery::Selector(&query), !all);
    } else {
        for child in super::fragment_children(&vm.current_this).unwrap_or_default() {
            let id = extract_node_id(&child);
            if get_bridge(vm).is_some_and(|bridge| {
                query.matches_live(bridge, id, &super::selector::Query::live(bridge, id))
            }) {
                found.push(id);
            }
            if all || found.is_empty() {
                found.extend(super::find_descendants(vm, id, super::ElementQuery::Selector(&query), !all));
            }
            if !all && !found.is_empty() {
                break;
            }
        }
    }
    if !all {
        return found.first().map_or(JsValue::Null, |&id| make_element(vm, id));
    }
    let nodes = found.into_iter().map(|id| make_element(vm, id)).collect();
    crate::js::lists::make(vm, crate::js::lists::List::Nodes, nodes)
}

/// The base HTMLElement constructor runs both for a registry upgrade and
/// for `new RegisteredClass()`. In the second case the JS object already
/// exists, but it does not yet have a DOM identity or native methods.
pub(in crate::js) fn html_constructor(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let target = vm.current_this.clone();
    let registry = vm.get_global("customElements");
    let constructing = registry.get_property("__constructing");
    if extract_node_id(&target) != -9999 {
        // A class passes the upgraded element itself through super().
        let name = target.get_property("localName").to_js_string();
        if constructing.get_property(&name).strict_eq(&target) {
            constructing.set_property(name, JsValue::Undefined);
        }
        return target;
    }
    let ctor = target.get_property("constructor");
    let JsValue::Object(entries) = registry.get_property("__entries") else {
        return target;
    };
    let tag = entries
        .borrow()
        .properties
        .iter()
        .find(|(_, value)| value.value.strict_eq(&ctor))
        .map(|(tag, _)| tag.to_ascii_uppercase());
    let Some(tag) = tag else {
        vm.throw_native(vm.make_type_error("Illegal constructor"));
        return JsValue::Undefined;
    };
    // Constructors written as plain functions call Reflect.construct, which
    // knows nothing of the element being upgraded. It is handed out once;
    // later constructions of the same definition create new elements.
    let name = tag.to_ascii_lowercase();
    let upgrading = constructing.get_property(&name);
    if upgrading.is_object() {
        constructing.set_property(name, JsValue::Undefined);
        return upgrading;
    }
    let Some(bridge) = get_bridge(vm) else {
        return target;
    };
    let id = bridge.alloc_virtual_id();
    bridge.mutations.push(DomMutation::CreateElement {
        virtual_id: id,
        tag: tag.clone(),
    });
    bridge.virtual_nodes.push(VirtualNode {
        id,
        tag,
        attrs: Vec::new(),
        text_content: String::new(),
        child_ids: Vec::new(),
        parent_id: None,
    });
    let handle = make_element(vm, id);
    if let (JsValue::Object(dst), JsValue::Object(src)) = (&target, handle) {
        let mut dst = dst.borrow_mut();
        let mut src = src.borrow_mut();
        dst.properties.append(&mut src.properties);
        dst.set_hook = src.set_hook;
        dst.set_hook_data = src.set_hook_data;
        let hooks = registry.get_property("__lifecycle").get_property(&name);
        dst.set_hidden("__lifecycle".into(), hooks);
        dst.set_hidden("__upgraded".into(), JsValue::Bool(true));
        mark_defined(vm, id);
        if let Some(bridge) = get_bridge(vm) {
            bridge.element_wrappers.insert(id, target.clone());
        }
    }
    target
}

/// Lets style sheets match `:defined`.
fn mark_defined(vm: &mut Vm, node_id: i64) {
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetAttribute {
            node_id, name: crate::dom::DEFINED.into(), value: String::new(),
        });
    }
}

pub(super) fn attribute_changed(vm: &mut Vm, name: &str, old: JsValue, value: JsValue) {
    super::slots::attribute_changed(vm, name);
    notify_attribute(vm, vm.current_this.clone(), name, old, value);
}

fn notify_attribute(vm: &mut Vm, target: JsValue, name: &str, old: JsValue, value: JsValue) {
    if !target.get_property("__upgraded").to_boolean() {
        return;
    }
    let hooks = target.get_property("__lifecycle");
    let callback = hooks.get_property("attributeChangedCallback");
    if !matches!(callback, JsValue::Function(_)) {
        return;
    }
    let observed = hooks.get_property("observedAttributes");
    if let JsValue::Array(names) = observed {
        if names
            .borrow()
            .elements
            .values()
            .any(|v| v.to_js_string() == name)
        {
            vm.call_value(
                &callback,
                &[JsValue::String(name.into()), old, value, JsValue::Null],
                target,
            );
        }
    }
}

pub(in crate::js) fn upgrade_defined(vm: &mut Vm, tag: &str) {
    let Some(bridge) = get_bridge(vm) else { return };
    // Definitions often precede the first instance. Avoid walking every child
    // collection for each entry in a large component library.
    let dom = bridge.dom();
    if !bridge.virtual_nodes.iter().any(|node| node.tag.eq_ignore_ascii_case(tag))
        && !(0..dom.nodes.len()).any(|id| dom.has_tag_name(id, tag))
    {
        return;
    }
    // Snapshot candidates in shadow-including tree order before invoking JS.
    // The committed arena also contains detached nodes and misses live moves.
    let shadows: alloc::collections::BTreeMap<_, _> = bridge.virtual_nodes.iter()
        .filter(|node| node.attrs.iter().any(|(key, _)| key == SHADOW))
        .filter_map(|node| node.parent_id.map(|host| (host, node.id)))
        .collect();
    let mut ids = Vec::new();
    let mut pending = alloc::vec![0];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if id == -9999 || !seen.insert(id) {
            continue;
        }
        if super::read_tag_name(vm, id).eq_ignore_ascii_case(tag) {
            ids.push(id);
        }
        pending.extend(read_all_child_ids(vm, id).into_iter().rev());
        let committed = get_bridge(vm).and_then(|bridge| {
            let node = bridge.dom().nodes.get(usize::try_from(id).ok()?)?;
            node.children.iter().find(|&&child| bridge.dom().is_shadow_root(child)).map(|&child| child as i64)
        });
        if let Some(shadow) = shadows.get(&id).copied().or(committed) {
            pending.push(shadow);
        }
    }
    for id in ids {
        let element = make_element(vm, id);
        upgrade(vm, &element, tag);
        connected(vm, id);
    }
}

pub(in crate::js) fn upgrade(vm: &mut Vm, node: &JsValue, tag: &str) {
    if !tag.contains('-') || node.get_property("__upgraded").to_boolean() {
        return;
    }
    let registry = vm.get_global("customElements");
    let name = tag.to_ascii_lowercase();
    let ctor = registry.get_property("__entries").get_property(&name);
    if !matches!(ctor, JsValue::Function(_)) {
        return;
    }
    let hooks = registry.get_property("__lifecycle").get_property(&name);
    // Parsed nodes and deep imports already have attributes at upgrade.
    // Snapshot in document order before construction so constructor writes
    // are not replayed a second time as initial attribute changes.
    let initial = if matches!(hooks.get_property("observedAttributes"),
        JsValue::Array(names) if names.borrow().length > 0)
    {
        super::node_attributes(vm, extract_node_id(node))
    } else {
        Vec::new()
    };
    node.set_hidden_property("__lifecycle".into(), hooks);
    node.set_hidden_property("__upgraded".into(), JsValue::Bool(true));
    // HTML construction stack: one current element per definition, with the
    // outer one restored after a nested upgrade.
    let mut constructing = registry.get_property("__constructing");
    if !constructing.is_object() {
        constructing = JsValue::new_object();
        registry.set_hidden_property("__constructing".into(), constructing.clone());
    }
    let outer = constructing.get_property(&name);
    constructing.set_property(name.clone(), node.clone());
    let earlier = vm.last_exception.take();
    vm.construct_into(&ctor, &[], node.clone());
    constructing.set_property(name, outer);
    if vm.last_exception.is_some() || vm.pending_exception.is_some() {
        // A failed element never hears from its definition (HTML 4.13.5).
        node.set_hidden_property("__lifecycle".into(), JsValue::Undefined);
        crate::js::errors::settle(vm, "custom element");
        vm.last_exception = earlier;
        return;
    }
    vm.last_exception = earlier;
    mark_defined(vm, extract_node_id(node));
    for (name, value) in initial {
        if vm.pending_exception.is_some() {
            break;
        }
        notify_attribute(vm, node.clone(), &name, JsValue::Null, JsValue::String(value.into()));
    }
}

/// `customElements.upgrade(root)`: also for trees outside the document.
pub(in crate::js) fn upgrade_tree(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut pending = alloc::vec![args.first().map_or(-9999, extract_node_id)];
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    while let Some(id) = pending.pop() {
        if id == -9999 || !seen.insert(id) {
            continue;
        }
        pending.extend(read_all_child_ids(vm, id).into_iter().rev());
        let wrapper = get_bridge(vm).and_then(|bridge| bridge.element_wrappers.get(&id).cloned());
        if let Some(node) = wrapper {
            pending.push(extract_node_id(&node.get_property("shadowRoot")));
        }
        if is_defined(vm, id) {
            found.push(id);
        }
    }
    for id in found {
        let node = make_element(vm, id);
        let tag = super::read_tag_name(vm, id);
        upgrade(vm, &node, &tag);
    }
    JsValue::Undefined
}

fn is_defined(vm: &mut Vm, id: i64) -> bool {
    let tag = super::read_tag_name(vm, id);
    tag.contains('-') && matches!(
        vm.get_global("customElements").get_property("__entries").get_property(&tag.to_ascii_lowercase()),
        JsValue::Function(_)
    )
}

/// Without definitions there is no element to upgrade or notify.
fn any_defined(vm: &mut Vm) -> bool {
    matches!(vm.get_global("customElements").get_property("__entries"),
        JsValue::Object(entries) if !entries.borrow().properties.is_empty())
}

/// Live JS parent links take precedence over a stale layout parent.
pub(super) fn inserted(vm: &mut Vm, parent: &JsValue, id: i64) {
    super::slots::children_changed(vm, parent);
    if !any_defined(vm) && !super::slots::in_use(vm) {
        return;
    }
    let mut node = parent.clone();
    let mut seen = BTreeSet::new();
    loop {
        let parent_id = extract_node_id(&node);
        if parent_id == 0 || node.strict_eq(&vm.get_global("document")) {
            react(vm, id, true, true);
            return;
        }
        if parent_id == -9999 || !seen.insert(parent_id) {
            // Moved out of the document into a detached tree.
            react(vm, id, true, false);
            return;
        }
        let host = node.get_property("__shadowHost");
        node = if host.is_object() { host } else { super::live_parent(vm, &node) };
    }
}

pub(super) fn connected(vm: &mut Vm, id: i64) {
    react(vm, id, false, true);
}

pub(in crate::js) fn removed(vm: &mut Vm, node: &JsValue) {
    if any_defined(vm) {
        react(vm, extract_node_id(node), true, false);
    }
}

/// Queue the reactions of a whole subtree before the first callback runs,
/// as callbacks may change the tree (HTML spec §4.13.6).
fn react(vm: &mut Vm, id: i64, leave: bool, enter: bool) {
    let mut seen = BTreeSet::new();
    let mut pending = alloc::vec![id];
    let mut queue = Vec::new();
    let slots = enter && super::slots::in_use(vm);
    while let Some(id) = pending.pop() {
        if id == -9999 || !seen.insert(id) {
            continue;
        }
        if slots && super::read_tag_name(vm, id).eq_ignore_ascii_case("slot") {
            let slot = make_element(vm, id);
            super::slots::touched(vm, &slot);
        }
        let node = get_bridge(vm).and_then(|b| b.element_wrappers.get(&id).cloned());
        pending.extend(read_all_child_ids(vm, id).into_iter().rev());
        // Parsed descendants have no script object yet, but still come to life.
        let node = match node {
            Some(node) => node,
            None if enter && is_defined(vm, id) => make_element(vm, id),
            None => continue,
        };
        let shadow = extract_node_id(&node.get_property("shadowRoot"));
        if shadow != -9999 {
            pending.push(shadow);
        }
        let was = node.get_property("__connected").to_boolean();
        if leave && was {
            node.set_hidden_property("__connected".into(), JsValue::Bool(false));
        }
        let tag = super::read_tag_name(vm, id);
        if tag.contains('-') && (enter && !was || leave && was) {
            queue.push((node, tag, was));
        }
    }
    for (node, tag, was) in queue {
        if leave && was {
            notify(vm, &node, "disconnectedCallback");
        }
        if !enter {
            continue;
        }
        upgrade(vm, &node, &tag);
        if node.get_property("__upgraded").to_boolean()
            && !node.get_property("__connected").to_boolean()
        {
            node.set_hidden_property("__connected".into(), JsValue::Bool(true));
            notify(vm, &node, "connectedCallback");
        }
    }
}

fn notify(vm: &mut Vm, node: &JsValue, name: &str) {
    let callback = node.get_property("__lifecycle").get_property(name);
    if matches!(callback, JsValue::Function(_)) {
        vm.call_value(&callback, &[], node.clone());
    }
}

/// Keep keyboard delivery attached to the focused control while exposing
/// the enclosing host at each shadow boundary in the activeElement API.
pub(in crate::js) fn retarget_focus(vm: &mut Vm, root: Option<&JsValue>) -> JsValue {
    let mut active = vm.get_global("document").get_property("__activeElement");
    let mut id = extract_node_id(&active);
    let mut seen = BTreeSet::new();
    while id != -9999 && seen.insert(id) {
        let wrapper = get_bridge(vm).and_then(|b| b.element_wrappers.get(&id).cloned());
        if let Some(node) = wrapper {
            let host = node.get_property("__shadowHost");
            if host.is_object() {
                if root.is_some_and(|wanted| wanted.strict_eq(&node)) {
                    return active;
                }
                id = extract_node_id(&host);
                active = host;
                continue;
            }
            let parent = node.get_property("parentNode");
            if parent.is_object() {
                id = extract_node_id(&parent);
                continue;
            }
        }
        id = super::read_parent_id(vm, id);
    }
    if root.is_none() && active.is_object() {
        active
    } else {
        JsValue::Null
    }
}

fn shadow_active_element(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    retarget_focus(vm, Some(&vm.current_this.clone()))
}

pub(in crate::js) fn populate_shadow_prototype(proto: &JsValue) {
    proto.set_property("append".into(), native_fn("append", super::el_append));
    proto.set_property("prepend".into(), native_fn("prepend", super::el_prepend));
    proto.set_property("replaceChildren".into(), native_fn("replaceChildren", super::el_replace_children));
    super::install_reflected_accessors_value(proto, &["innerHTML"]);
    if let JsValue::Object(proto) = proto {
        let own = |name: &str, native| (String::from(name), libjs::value::Property::accessor(Some(native_fn(name, native)), None));
        let mut proto = proto.borrow_mut();
        proto.properties.insert("adoptedStyleSheets".into(), document::stylesheets::adopted_sheets_property());
        proto.properties.insert("styleSheets".into(), document::stylesheets::shadow_sheets_property());
        // Every tree carries its own host and mode.
        for (name, property) in [own("host", |_, _| JsValue::Null), own("mode", |_, _| JsValue::Undefined),
            own("activeElement", shadow_active_element)] {
            proto.properties.insert(name.into(), property);
        }
    }
}

/// Besides custom elements only these can hold a shadow tree (DOM §4.9).
const HOSTS: [&str; 18] = [
    "article", "aside", "blockquote", "body", "div", "footer", "h1", "h2", "h3",
    "h4", "h5", "h6", "header", "main", "nav", "p", "section", "span",
];

pub(super) fn attach_shadow(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let host = vm.current_this.clone();
    let mode = args
        .first()
        .map(|opts| opts.get_property("mode").to_js_string())
        .unwrap_or_default();
    if !matches!(mode.as_str(), "open" | "closed") {
        return JsValue::Null;
    }
    let declared = host.get_property("__declaredShadow");
    if declared.is_object() && declared.get_property("mode").to_js_string() == mode {
        // The first call takes over the tree from the markup, without its content.
        host.set_hidden_property("__declaredShadow".into(), JsValue::Undefined);
        let replace = declared.get_property("replaceChildren");
        vm.call_value(&replace, &[], declared.clone());
        return declared;
    }
    let tag = super::read_tag_name(vm, extract_node_id(&host)).to_ascii_lowercase();
    if host.get_property("__hasShadow").to_boolean() || !tag.contains('-') && !HOSTS.contains(&tag.as_str()) {
        return crate::js::window::exception::throw(vm, "NotSupportedError", "The element cannot get a shadow tree");
    }
    let parent_id = this_node_id(vm);
    let Some(b) = get_bridge(vm) else {
        return JsValue::Null;
    };
    let id = b.alloc_virtual_id();
    b.virtual_nodes.push(VirtualNode {
        id,
        tag: "DIV".into(),
        attrs: alloc::vec![(SHADOW.into(), mode.clone())],
        text_content: String::new(),
        child_ids: Vec::new(),
        parent_id: Some(parent_id),
    });
    b.mutations.push(DomMutation::CreateElement {
        virtual_id: id,
        tag: "div".into(),
    });
    b.mutations.push(DomMutation::AppendChild {
        parent_id,
        child_id: id,
    });
    wrap_shadow(vm, &host, id, &mode)
}

/// Give the wrapper of a host the shadow tree its markup came with.
pub(super) fn adopt_declared_shadow(vm: &mut Vm, host: &JsValue, node_id: i64) {
    let found = get_bridge(vm).and_then(|bridge| {
        let dom = bridge.dom();
        let node = dom.nodes.get(usize::try_from(node_id).ok()?)?;
        node.children.iter().find_map(|&child| Some((child as i64, String::from(dom.attr(child, SHADOW)?))))
    });
    if let Some((id, mode)) = found {
        let shadow = wrap_shadow(vm, host, id, &mode);
        host.set_hidden_property("__declaredShadow".into(), shadow);
    }
}

fn wrap_shadow(vm: &mut Vm, host: &JsValue, id: i64, mode: &str) -> JsValue {
    super::slots::shadow_attached(vm);
    let shadow = make_element(vm, id);
    shadow.set_hidden_property("__shadowHost".into(), host.clone());
    if let JsValue::Object(obj) = &shadow {
        // The layout container is private. Expose the correct node type and
        // prototype so a component can distinguish a shadow tree from a div.
        if let JsValue::Function(ctor) = vm.get_global("ShadowRoot") {
            let mut root = obj.borrow_mut();
            root.prototype = ctor.borrow().prototype.clone();
            for key in ["tagName", "localName", "shadowRoot"] {
                root.delete(key);
            }
            root.set("nodeName".into(), JsValue::String("#document-fragment".into()));
            super::set_js_parent(&mut root, &JsValue::Null);
            root.invalidate_shape();
        }
        obj.borrow_mut().properties.insert(
            "activeElement".into(),
            libjs::value::Property::accessor(
                Some(native_fn("get activeElement", shadow_active_element)),
                None,
            ),
        );
    }
    shadow.set_property(
        "getElementById".into(),
        native_fn("getElementById", document::frag_get_element_by_id),
    );
    shadow.set_property("host".into(), host.clone());
    shadow.set_property("mode".into(), JsValue::String(mode.into()));
    shadow.set_property("nodeType".into(), JsValue::Number(11.0));
    if let JsValue::Object(root) = &shadow {
        root.borrow_mut().properties.insert("adoptedStyleSheets".into(), document::stylesheets::adopted_sheets_property());
        root.borrow_mut().properties.insert("styleSheets".into(), document::stylesheets::shadow_sheets_property());
    }
    host.set_hidden_property("__hasShadow".into(), JsValue::Bool(true));
    host.set_hidden_property(super::slots::ROOT.into(), shadow.clone());
    if mode == "open" {
        host.set_property("shadowRoot".into(), shadow.clone());
    }
    shadow
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::{
        html,
        js::{selector, JsRuntime},
    };
    use alloc::string::String;

    #[test]
    fn character_data_aliases_share_length_and_commit_in_place() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main>before</main>");
        page.execute_js(&[String::from(r#"
            const main = document.querySelector("main");
            const old = main.firstChild;
            old.nodeValue = "a";
            console.log("parsed", old.data, old.textContent, old.length, main.textContent);
            const t = document.createTextNode("temporary");
            main.appendChild(t);
            t.data = "bc";
            console.log("new", t.nodeValue, t.textContent, t.length, main.textContent);
            t.textContent = "fter";
            console.log("final", t.data, t.nodeValue, t.length, t === main.lastChild);
        "#)]);
        let output = page.js_console().join(" ");
        for expected in ["parsed a a 1 a", "new bc bc 2 abc", "final fter fter 4 true"] {
            assert!(output.contains(expected), "{output}");
        }
        assert_eq!(page.dom().unwrap().text_content(0), "after");
    }

    #[test]
    fn siblings_are_inserted_and_replaced_in_loose_fragments() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main><u></u></main>");
        page.execute_js(&[String::from(r#"
            const make = tag => document.createElement(tag);
            const names = node => [...node.childNodes].map(child => child.nodeName).join();
            const f = document.createDocumentFragment(), anchor = document.createTextNode("");
            f.append(document.createComment(""), anchor);
            const a = make("a");
            anchor.before(a, "x");
            console.log("before", names(f), a.parentNode === f, a.nextSibling.data);
            anchor.after(make("b"));
            f.firstChild.replaceWith(make("i"), document.querySelector("u"));
            console.log("after", names(f), document.querySelector("u") === null);
            const inner = document.createDocumentFragment();
            inner.append(make("p"), make("q"));
            a.before(inner);
            a.remove();
            console.log("nested", names(f), inner.childNodes.length);
            document.querySelector("main").append(f);
            console.log("moved", names(document.querySelector("main")), f.childNodes.length);
        "#)]);
        let output = page.js_console().join(" ");
        for expected in [
            "before #comment,A,#text,#text true x", "after I,U,A,#text,#text,B true",
            "nested I,U,P,Q,#text,#text,B 0", "moved I,U,P,Q,#text,#text,B 0",
        ] {
            assert!(output.contains(expected), "{output}");
        }
        assert_eq!(page.dom().unwrap().text_content(0), "x");
    }

    #[test]
    fn text_content_replaces_live_children_before_fragment_transfer() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const main = document.querySelector("main");
            const f = document.createDocumentFragment(), n = document.createElement("div");
            f.appendChild(n);
            n.textContent = "old";
            f.appendChild(document.createComment("ignored"));
            console.log("initial", f.textContent, n.childNodes.length, f.firstChild === n);
            f.textContent = "ready";
            const text = f.firstChild;
            console.log("replace", f.textContent, text.nodeType, n.parentNode === null);
            main.appendChild(f);
            console.log("transfer", main.textContent, main.firstChild === text, f.textContent === "");
            n.textContent = null;
            console.log("clear", n.childNodes.length);
        "#)]);
        let output = page.js_console().join(" ");
        for expected in ["initial old 1 true", "replace ready 3 true", "transfer ready true true", "clear 0"] {
            assert!(output.contains(expected), "{output}");
        }
        assert_eq!(page.dom().unwrap().text_content(0), "ready");
    }

    #[test]
    fn fragment_connections_observe_all_siblings_before_nested_mutations() {
        let dom = html::parse("<main></main>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            var events = '';
            customElements.define('test-row', class extends HTMLElement {
                connectedCallback() {
                    events += this.id + this.parentNode.childNodes.length;
                    if (this.id === 'a') {
                        events += this.nextSibling.id;
                        this.appendChild(document.createElement('i'));
                    }
                }
            });
            for (const method of ['appendChild','insertBefore','append','prepend']) {
                const f = document.createDocumentFragment();
                const parent = document.createElement('div');
                document.querySelector('main').appendChild(parent);
                for (const id of ['a','b','c']) {
                    const row = document.createElement('test-row');
                    row.id = id;
                    f.appendChild(row);
                }
                if (method === 'insertBefore') parent.insertBefore(f, null);
                else parent[method](f);
                events += f.childNodes.length + ' ';
            }
        "#)]);
        assert_eq!(js.engine.vm().get_global("events").to_js_string(), "a3bb3c30 ".repeat(4));
    }

    #[test]
    fn deep_template_clones_copy_the_live_inert_fragment() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const t = document.createElement('template');
            t.innerHTML = '<div>word<!--anchor--></div>';
            const nested = document.createElement('template');
            nested.innerHTML = '<em></em>';
            t.content.firstChild.appendChild(nested);
            const c = t.cloneNode(true);
            const d = c.content.firstChild;
            console.log(t.cloneNode(false).content.childNodes.length, c !== t,
                        t.content !== c.content, d !== t.content.firstChild,
                        d.childNodes[1].nodeType, d.lastChild.content.firstChild.tagName,
                        d.parentNode === c.content, c.childNodes.length);
        "#)]);
        assert!(page.js_console().join(" ").contains("0 true true true 8 EM true 0"));
    }

    #[test]
    fn fragments_clone_live_children_and_keep_copies_independent() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const t = document.createElement('template');
            t.innerHTML = '<div>word<!--anchor--><i></i></div>';
            const d = t.content.firstChild;
            d.removeChild(d.lastChild);
            d.setAttribute('class','changed');
            d.append(document.createElement('strong'));
            const copy = document.importNode(t.content, true);
            console.log(copy !== t.content, copy.firstChild !== d, copy.firstChild.className,
                copy.firstChild.childNodes.length, copy.firstChild.firstChild.nodeType,
                copy.firstChild.childNodes[1].nodeType, copy.firstChild.lastChild.tagName);
            const f = document.createDocumentFragment();
            f.appendChild(document.createElement('section'));
            console.log(f.cloneNode(false).childNodes.length, f.cloneNode(true).firstChild.tagName,
                        d.cloneNode(false) !== d, d.cloneNode(false).childNodes.length);
            f.prepend("head", document.createComment("marker"));
            const list = f.childNodes;
            const mixed = f.cloneNode(true);
            console.log(list.length, f.children.length, mixed.firstChild.nodeType,
                        mixed.firstChild.nextSibling.nodeType, mixed.lastChild.tagName);
            f.replaceChildren(document.createElement("article"));
            console.log(list.length, f.firstChild.tagName, mixed.childNodes.length);
        "#)]);
        assert_eq!(page.js_console().join(" "), "true true changed 3 3 8 STRONG 0 SECTION true 0 3 1 3 8 SECTION 1 ARTICLE 3");
    }

    #[test]
    fn hidden_property_roundtrips_and_reveals_content() {
        let mut page = crate::WebView::new_headless(300, 200);
        page.set_html_no_js("<main hidden style='height:37px'>shown</main>");
        page.execute_js(&[String::from(r#"
            const box = document.querySelector("main");
            console.log(box.hidden);
            box.hidden = false;
            console.log(box.hasAttribute("hidden"));
            box.setAttribute("HIDDEN", "UNTIL-FOUND");
            console.log(box.hidden);
            box.hidden = "false";
            console.log(box.hidden, box.getAttribute("hidden") === "");
            box.removeAttribute("hidden");
            console.log(box.hidden);
            box.hidden = true;
            box.hidden = false;
        "#)]);
        assert_eq!(page.js_console().join(" "), "true false until-found true true false");
        page.relayout();
        let id = crate::js::query_selector(page.dom().unwrap(), "main").unwrap();
        assert_eq!(page.node_bounds(id).unwrap().3, 37);
    }

    #[test]
    fn component_models_do_not_replace_element_content() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main><test-results><span>old</span></test-results></main>");
        page.execute_js(&[String::from(r#"
            const card = document.querySelector("test-results");
            const model = {rows:[1, 2]};
            console.log("data" in document.createElement("div"), "data" in card);
            card.data = model;
            const text = card.querySelector("span").firstChild;
            text.data = "new";
            console.log(card.data === model, text.data);
        "#)]);
        page.execute_js(&[String::from(r#"
            console.log(document.querySelector("test-results span").textContent);
        "#)]);
        assert_eq!(page.js_console().join(" "), "false false true new new");
    }

    #[test]
    fn component_text_is_not_a_native_dom_property() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const card = document.createElement("test-title");
            const model = {runs:[{text:"Title"}]};
            console.log("text" in card, "text" in document.createElement("span"));
            card.text = model;
            console.log(card.text === model, card.textContent === "");
            for (const tag of ["a", "option", "script", "title"]) {
                const node = document.createElement(tag);
                const reflected = "text" in node;
                node.text = "Hello";
                console.log(reflected && node.text === "Hello");
            }
        "#)]);
        assert_eq!(page.js_console().join(" "), "false false true true true true true true");
    }

    #[test]
    fn detached_fragment_matches_selector_chains_before_commit() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const box = document.createElement('div');
            box.innerHTML = '<section><div class="group"><b></b> <span id="one"></span><span id="two"></span></div><i></i></section>';
            const frag = document.createDocumentFragment();
            frag.appendChild(box.firstChild);
            const first = frag.querySelector('.group span');
            console.log(first && first.id,
                        frag.querySelectorAll('section > .group span').length,
                        frag.querySelector('section > span') === null,
                        frag.querySelector('.group i') === null,
                        frag.querySelector('.group > b + span') === first,
                        frag.querySelectorAll('.group > b ~ span').length);
        "#)]);
        assert_eq!(page.js_console().join(" "), "one 2 true true true 2");
    }

    #[test]
    fn fragment_selectors_are_shared_and_support_shadow_receivers() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const query = DocumentFragment.prototype.querySelector;
            const frag = document.createDocumentFragment();
            class Wrapped extends DocumentFragment {
                querySelector(name) { return query.call(this, name); }
            }
            const wrapped = new Wrapped();
            const child = document.createElement('span');
            wrapped.append(child);
            const root = document.querySelector("main").attachShadow({mode:"open"});
            root.append(wrapped);
            console.log(frag.querySelector === query, wrapped instanceof Wrapped,
                        wrapped.querySelector === Wrapped.prototype.querySelector,
                        wrapped.nodeType, wrapped.querySelector("span") === null,
                        query.call(root, "span") === child,
                        DocumentFragment.prototype.querySelectorAll.call(root, "span").length);
        "#)]);
        assert_eq!(page.js_console().join(" "), "true true true 11 true true 1");
    }

    #[test]
    fn shadow_root_keeps_fragment_identity_and_its_own_search_scope() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[String::from(r#"
            const host = document.querySelector("main");
            const root = host.attachShadow({mode:"open"});
            const content = document.createElement("span");
            root.append(content);
            console.log(root instanceof ShadowRoot, root instanceof DocumentFragment,
                        root instanceof Node, root instanceof Element, root.host === host,
                        root.nodeName, root.tagName, root.querySelector("span") === content,
                        document.querySelector("span") === null,
                        content.parentNode === root, content.parentElement === null,
                        root.parentNode === null, content.getRootNode() === root,
                        content.getRootNode({composed:true}) === host.getRootNode());
        "#)]);
        assert_eq!(page.js_console().join(" "), "true true true false true #document-fragment undefined true true true true true true true");
    }

    #[test]
    fn copies_of_a_template_have_the_changed_text() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html_no_js("<body><p>old</p></body>");
        page.execute_js(&[String::from(r#"
            const t = document.createElement("template");
            t.innerHTML = "<b>[[a]]</b><!--c--><i>[[b]]</i>";
            const [b, note, i] = t.content.childNodes;
            b.firstChild.textContent = " ";
            Object.getOwnPropertyDescriptor(Node.prototype, "nodeValue").set.call(i.firstChild, "new");
            note.data = "d";
            for (const copy of [document.importNode(t.content, true), t.content.cloneNode(true), t.cloneNode(true).content])
                console.log(JSON.stringify([...copy.childNodes].map(node => node.textContent)));
            const p = document.querySelector("p");
            p.firstChild.data = "changed";
            console.log(p.cloneNode(true).textContent, p.nodeValue, p.firstChild.nodeValue, document.nodeValue);
        "#)]);
        let copy = r#"[" ","d","new"]"#;
        assert_eq!(page.js_console().join(" "), alloc::format!("{copy} {copy} {copy} changed null changed null"));
    }

    #[test]
    fn focus_is_retargeted_across_nested_shadow_boundaries() {
        let mut dom = html::parse("<body><div></div></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(
            &dom,
            "https://a.test/",
            &[String::from(
                r#"
            const host = document.querySelector("div");
            const outer = host.attachShadow({mode:"open"});
            const middle = document.createElement('section');
            outer.appendChild(middle);
            const inner = middle.attachShadow({mode:"open"});
            const field = document.createElement("input");
            inner.appendChild(field);
            field.focus();
            window.retargeted = document.activeElement === host &&
                outer.activeElement === middle && inner.activeElement === field;
        "#,
            )],
        );
        assert!(js
            .engine
            .vm()
            .get_global("window")
            .get_property("retargeted")
            .to_boolean());
        js.apply_mutations(&mut dom);
        assert!(js.eval_with_dom(
            "document.activeElement === host && outer.activeElement === middle && inner.activeElement === field",
            &dom
        ).to_boolean());
        let target = js.keyboard_target(&dom).unwrap();
        assert!(dom.tag(target) == Some(crate::dom::Tag::Input));
        assert!(js
            .eval_with_dom(
                "field.blur(); inner.activeElement === null && outer.activeElement === null",
                &dom
            )
            .to_boolean());
    }

    #[test]
    fn tree_walker_retargets_clones_and_finds_comment_anchors() {
        let dom = html::parse("<body></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            const tpl = document.createElement('template');
            tpl.innerHTML = '<div @change="one" .value="two">plain<!--anchor--><i></i><?part></div><!--end--><b></b>';
            const walker = document.createTreeWalker(document,
                NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
            function scan(fragment) {
                walker.currentNode = fragment;
                const div = walker.nextNode();
                const comment = walker.nextNode();
                const item = walker.nextNode();
                const part = walker.nextNode();
                return div === fragment.firstChild && div.hasAttributes() &&
                    div.getAttributeNames().join(",") === "@change,.value" &&
                    comment.nodeType === 8 && comment.data === "anchor" &&
                    item.tagName === "I" && part.data === "?part" &&
                    walker.nextNode().nextSibling === fragment.lastElementChild &&
                    walker.nextNode().tagName === "B" && walker.nextNode() === null;
            }
            window.scanned = scan(tpl.content) && scan(document.importNode(tpl.content, true));
        "#)]);
        assert!(js
            .engine
            .vm()
            .get_global("window")
            .get_property("scanned")
            .to_boolean());
    }

    #[test]
    fn event_subclasses_keep_data_and_target_specific_subscriptions() {
        let dom = html::parse("<body></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(
            &dom,
            "https://a.test/",
            &[String::from(
                r#"
            class Saved extends Event {
                static { this.nameOfEvent = "saved"; }
                constructor(value) { super(Saved.nameOfEvent); this.value = value; }
            }
            class Model extends EventTarget {}
            const model = new Model(), other = new Model();
            let results = "";
            function listener(event) {
                if (event instanceof Saved && event.target === model && this === model)
                    results += event.value;
            }
            model?.addEventListener?.("saved", listener);
            other.dispatchEvent(new Saved("other"));
            model.dispatchEvent(new Saved("yes"));
            model.removeEventListener("saved", listener);
            model.dispatchEvent(new Saved("no"));
            window.results = results;
        "#,
            )],
        );
        assert_eq!(
            js.engine
                .vm()
                .get_global("window")
                .get_property("results")
                .to_js_string(),
            "yes"
        );
    }

    #[test]
    fn template_owns_its_first_element_and_clones_nested_nodes() {
        let mut dom=html::parse("<body><template id='tpl'><section><input id='entry'></section></template><main></main></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(
            &dom,
            "https://a.test/",
            &[String::from(
                r#"
             const template = document.getElementById('tpl');
             const clone = template.content.firstElementChild.cloneNode(true);
             document.querySelector('main').appendChild(clone);
             const t=document.createElement('template');
             t.innerHTML='<section><input class="second"></section>';
             const imported=document.importNode(t.content,true);
             const input=imported.querySelector('.second');
             input.setAttribute('value','ok');
             document.querySelector('main').appendChild(imported);
        "#,
            )],
        );
        js.apply_mutations(&mut dom);
        assert!(selector::find_first(&dom, "main > section > #entry").is_some());
        assert_eq!(selector::find_all(&dom, "#entry").len(), 1);
        assert!(selector::find_first(&dom, "main input.second[value=ok]").is_some());
    }

    #[test]
    fn compares_lazy_parsed_nodes_and_document_type() {
        let dom = html::parse("<!doctype html><html><body><p><b></b></p><i></i></body></html>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            const a = document.querySelector("b"), b = document.querySelector("i");
            globalThis.observed = [a.compareDocumentPosition(b), b.compareDocumentPosition(a),
                document.doctype.compareDocumentPosition(a),
                document.compareDocumentPosition(document.doctype),
                b.compareDocumentPosition(document)].join("/");
        "#)]);
        assert_eq!(js.engine.vm().get_global("observed").to_js_string(), "4/2/4/20/10");
    }

    #[test]
    fn compares_live_tree_order_across_moves_and_shadow_boundaries() {
        let dom = html::parse("<html><body></body></html>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            const root = document.createElement('main');
            document.body.appendChild(root);
            const a = document.createElement('span'), b = document.createTextNode('b');
            const f = document.createDocumentFragment();
            f.appendChild(a); f.appendChild(b);
            const pos = (x, y) => x.compareDocumentPosition(y);
            const checks = [pos(a, a), pos(f, b), pos(a, f), pos(a, b), pos(b, a)];
            root.appendChild(f);
            checks.push(pos(document, b), pos(b, document), pos(a, b));
            root.insertBefore(b, a);
            checks.push(pos(a, b), pos(b, a));
            const shadow = root.attachShadow({mode:'open'});
            const child = document.createElement('i');
            shadow.appendChild(child);
            const sep = pos(root, child);
            checks.push(pos(shadow, child), sep & 33, sep ^ pos(child, root), sep === pos(root, child));
            try { pos(a, null); } catch (e) { checks.push(e.name); }
            globalThis.observed = checks.join('/');
        "#)]);
        assert_eq!(js.engine.vm().get_global("observed").to_js_string(),
                   "0/20/10/4/2/20/10/4/2/4/20/33/6/true/TypeError");
    }

    #[test]
    fn template_clones_defer_custom_element_upgrade_until_adoption() {
        let dom = html::parse("<body></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            let calls = '';
            const template = document.createElement('template');
            template.innerHTML = '<div><x-entry title="pending"></x-entry></div>';
            class Entry extends HTMLElement {
                static get observedAttributes() { return ['title']; }
                constructor() { super(); calls += 'C'; }
                attributeChangedCallback(name, old, value) { calls += value; }
                connectedCallback() { calls += '+'; }
            }
            customElements.define('x-entry', Entry);
            const copy = template.content.cloneNode(true);
            calls += '/';
            copy.firstChild.firstChild.removeAttribute('title');
            document.body.appendChild(copy);
            calls += '/';
            const imported = document.importNode(template.content, true);
            calls += '/';
            document.body.appendChild(imported);
            globalThis.observed = calls;
        "#)]);
        assert_eq!(js.engine.vm().get_global("observed").to_js_string(), "/C+/Cpending/+");
    }

    #[test]
    fn function_constructors_receive_the_upgraded_element() {
        let dom = html::parse("<body><old-card x='1'></old-card></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            var log = '';
            function Base() { return Reflect.construct(HTMLElement, [], this.constructor); }
            Base.prototype = Object.create(HTMLElement.prototype);
            function Card(nested) {
                var self = Base.call(this) || this;
                self.state = 'S';
                // The element is handed out once: this one is a new element.
                if (nested !== false) self.inner = new Card(false);
                return self;
            }
            Card.prototype = Object.create(Base.prototype);
            Card.prototype.constructor = Card;
            Card.observedAttributes = ['x'];
            Card.prototype.attributeChangedCallback = function(name, old, value) {
                log += this.state + value;
            };
            Card.prototype.connectedCallback = function() { log += '+'; };
            var parsed = document.querySelector('old-card');
            customElements.define('old-card', Card);
            log += parsed.inner !== parsed && parsed.inner.state;
            var made = document.createElement('old-card');
            made.setAttribute('x', '2');
            log += made instanceof Card;
        "#)]);
        assert_eq!(js.engine.vm().get_global("log").to_js_string(), "S1+SS2true");
    }

    #[test]
    fn existing_observed_attributes_precede_custom_element_connection() {
        let dom = html::parse("<body><test-upgrade title='A' modal></test-upgrade></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            window.trace = '';
            const template = document.createElement('template');
            template.innerHTML = '<test-upgrade modal title="B" other="ignored"></test-upgrade>';
            class Panel extends HTMLElement {
                static get observedAttributes() { return ['title', 'modal']; }
                constructor() { super(); window.trace += 'C'; }
                attributeChangedCallback(name, old, value) {
                    window.trace += name + '=' + old + '/' + value + ';';
                }
                connectedCallback() { window.trace += '+'; }
            }
            customElements.define('test-upgrade', Panel);
            document.body.appendChild(document.importNode(template.content, true));
        "#)]);
        let window = js.engine.vm().get_global("window");
        assert_eq!(window.get_property("trace").to_js_string(),
                   "Ctitle=null/A;modal=null/;+Cmodal=null/;title=null/B;+");
    }

    #[test]
    fn definition_retains_lifecycle_callbacks_and_observed_attributes() {
        let dom = html::parse("<body></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            var events = '', reads = 0;
            const attrs = ['title'];
            class Base extends HTMLElement {
                get connectedCallback() {
                    reads++;
                    return function(){events+=this.localName;};
                }
                static get observedAttributes(){return attrs;}
                attributeChangedCallback(name, old, value){events+=value;}
            }
            class Card extends Base {}
            customElements.define('test-card',Card);
            attrs.length=0;
            delete Base.prototype.connectedCallback;
            delete Base.prototype.attributeChangedCallback;
            const item = document.createElement('test-card');
            document.body.appendChild(item);
            item.setAttribute('title','ready');
        "#)]);
        assert_eq!(js.engine.vm().get_global("reads").to_number(), 1.);
        assert_eq!(js.engine.vm().get_global("events").to_js_string(), "test-cardready");
    }

    #[test]
    fn replacements_connect_custom_elements_and_keep_the_same_order_after_commit() {
        let mut dom = html::parse("<body></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            var hits = '';
            customElements.define('test-child', class extends HTMLElement {
                connectedCallback(){hits+=this.id;}
            });
            function child(id) {
                const node = document.createElement('test-child');
                node.setAttribute('id', id);
                return node;
            }
            const parent = document.createElement('main');
            const button = document.createElement('button');
            parent.appendChild(button);
            document.body.appendChild(parent);
            parent.replaceChild(child('a'), button);
            const second = child('b');
            parent.replaceChildren(second);
            const first = child('c');
            second.before(first);
            first.after(child('d'));
            second.replaceWith(child('e'));
            let detached = document.createElement('aside');
            detached.replaceChildren(child('f'));
            var order = Array.from(parent.children).map(node=>node.id).join('');
        "#)]);
        assert_eq!(js.engine.vm().get_global("hits").to_js_string(), "abcde");
        assert_eq!(js.engine.vm().get_global("order").to_js_string(), "cde");
        js.apply_mutations(&mut dom);
        let ids = selector::find_all(&dom, "main > test-child");
        let order: String = ids.iter().filter_map(|&id| dom.attr(id, "id")).collect();
        assert_eq!(order, "cde");
    }

    #[test]
    fn inserted_field_receives_focus_events_instead_of_mouse_events() {
        let dom = html::parse("<body></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            const input = document.createElement('input');
            document.body.appendChild(input);
            var events = [];
            for (const name of ['focus','focusin','blur','focusout']) {
                input.addEventListener(name, e => {
                    if(e instanceof FocusEvent && !(e instanceof MouseEvent) && !e.cancelable) {
                        events.push(e.type);
                    }
                });
            }
            input.focus();
            input.blur();
        "#)]);
        assert_eq!(js.engine.vm().get_global("events").to_js_string(), "focus,focusin,blur,focusout");
    }

    #[test]
    fn composed_custom_events_reach_live_ancestors_and_respect_shadow_boundaries() {
        let dom = html::parse("<body><main></main></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            var events = '';
            function run(mode, composed) {
                const host = document.createElement('section');
                document.body.appendChild(host);
                const root = host.attachShadow({mode});
                const item = document.createElement('test-item');
                root.appendChild(item);
                root.addEventListener('mounted', function(e) {
                    if(e.composedPath()[0]===item && e.target===item) events+='i';
                });
                host.addEventListener('mounted', function(e) {
                    const path=e.composedPath();
                    if(e.target===host && e.eventPhase===2 && path[path.length-1]===window
                        && path[0]===(mode==='closed'?host:item)) events+='h';
                });
                const event = new CustomEvent('mounted', {bubbles:true, composed});
                item.dispatchEvent(event);
                if(event.currentTarget===null && event.eventPhase===0 && !event.composedPath().length) events+='.';
            }
            run('open',true);
            run('open',false);
            run('closed',true);
        "#)]);
        assert_eq!(js.engine.vm().get_global("events").to_js_string(), "ih.i.ih.");
    }

    #[test]
    fn failed_elements_get_no_callbacks_and_trees_upgrade_on_demand() {
        let mut page = crate::WebView::new(400, 300);
        page.set_html_no_js("<body><x-bad a=1></x-bad></body>");
        page.execute_js(&[String::from(r#"
            const log = [];
            class Bad extends HTMLElement {
                static observedAttributes = ['a'];
                constructor() { super(); log.push('made'); throw new Error('broken'); }
                connectedCallback() { log.push('connected'); }
                attributeChangedCallback() { log.push('attribute'); }
            }
            customElements.define('x-bad', Bad);
            const bad = document.querySelector('x-bad');
            bad.setAttribute('a', 2); document.body.append(bad);
            const box = document.createElement('div'), late = document.createElement('x-late');
            box.append(late);
            customElements.define('x-late', class extends HTMLElement { constructor() { super(); this.up = true; } });
            const before = late.up;
            customElements.upgrade(box);
            console.log([log, before, late.up].join());
        "#)]);
        let out = page.js_console().join("\n");
        assert!(out.contains("made,,true"), "{out}");
        assert!(out.contains("broken"), "{out}");
    }

    #[test]
    fn nested_components_of_parsed_markup_come_to_life() {
        let dom = html::parse("<body><main></main></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            class A extends HTMLElement {
                constructor() { super(); this.up = 1; }
                connectedCallback() { this.on = (this.on || 0) + 1; }
            }
            customElements.define('x-a', A);
            const markup = '<x-a></x-a><p><x-a><x-a></x-a></x-a></p>';
            const main = document.querySelector('main');
            const ways = [
                d => { d.innerHTML = markup; },
                d => d.insertAdjacentHTML('beforeend', markup),
                d => { const e = document.createElement('i'); d.append(e); e.outerHTML = markup; },
                d => { const e = document.createElement('div'); e.innerHTML = markup; d.append(e); },
            ];
            var seen = ways.map(way => {
                const d = document.createElement('div');
                main.append(d);
                way(d);
                return [...d.querySelectorAll('x-a')].map(e => '' + e.up + e.on).join();
            }).join(' ') + ' ' + main.querySelectorAll('i').length;
        "#)]);
        assert_eq!(js.engine.vm().get_global("seen").to_js_string(), "11,11,11 11,11,11 11,11,11 11,11,11 0");
    }

    #[test]
    fn late_definition_upgrades_live_shadow_and_pending_light_dom_only() {
        let dom = html::parse("<body><main></main></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(&dom, "https://a.test/", &[String::from(r#"
            const host = document.createElement('section');
            host.innerHTML = '<test-late id="light"></test-late>';
            const root = host.attachShadow({mode:'open'});
            const inside = document.createElement('test-late');
            inside.setAttribute('id', 'shadow');
            root.appendChild(inside);
            const detached = document.createElement('test-late');
            detached.setAttribute('id', 'later');
            document.body.appendChild(host);
            var events = '';
            customElements.define('test-late', class extends HTMLElement {
                connectedCallback(){events += this.getAttribute('id') + ' ';}
            });
            var first = events;
            host.appendChild(detached);
        "#)]);
        assert_eq!(js.engine.vm().get_global("first").to_js_string(), "shadow light ");
        assert_eq!(js.engine.vm().get_global("events").to_js_string(), "shadow light later ");
    }

    #[test]
    fn defined_custom_element_installs_open_shadow_and_connected_listener() {
        let mut dom = html::parse("<body><test-card></test-card></body>");
        let mut js = JsRuntime::new();
        js.execute_script_sources(
            &dom,
            "https://a.test/",
            &[String::from(
                r#"
             const t=document.createElement('template');
             t.innerHTML='<section><input class="entry"></section>';
             class Card extends HTMLElement {
                constructor(){
                   super();
                   const nodes=document.importNode(t.content,true);
                   this.field=nodes.querySelector('.entry');
                   this.attachShadow({mode:'open'}).append(nodes);
                }
                connectedCallback(){this.field.setAttribute('value','connected');}
             }
             customElements.define('test-card',Card);
        "#,
            )],
        );
        js.apply_mutations(&mut dom);
        assert!(selector::find_first(&dom, ".entry").is_none());
        let id = selector::find_first(&dom, "test-card").unwrap();
        let shadow = *dom.get(id).children.first().expect("shadow attached");
        assert_eq!(dom.attr(shadow, super::SHADOW), Some("open"));
        let field = selector::tree_order(&dom, shadow, false)
            .find(|&id| dom.attr(id, "class") == Some("entry"))
            .unwrap();
        assert_eq!(dom.attr(field, "value"), Some("connected"));
    }
}

/// Consent dialogs write their rules as text and add to them as markup.
#[test]
fn style_text_and_markup_are_the_same() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html("<head></head><p id=p>x</p>");
    page.execute_js(&[String::from(r#"
        const css = '#p{color:rgb(1,2,3)}/*a<b&c*/', seen = [];
        const e = document.createElement('style');
        e.id = 's'; e.textContent = css; seen.push(e.innerHTML === css);
        document.head.append(e);
        const again = document.head.querySelector('#s');
        again.innerHTML = again.innerHTML + '#p{top:1px}';
        seen.push(again.textContent === css + '#p{top:1px}', again.childNodes.length);
        again.textContent = css + ' '; seen.push(again.innerHTML === css + ' ');
        const s = document.createElement('script');
        s.innerHTML = 'window.ran = 1 < 2 && 3'; document.head.append(s);
        seen.push(s.text, window.ran, getComputedStyle(document.getElementById('p')).color);
        window.seen = seen.join('|');
    "#)]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "true|true|1|true|window.ran = 1 < 2 && 3|3|rgb(1, 2, 3)");
}

#[test]
fn detached_inner_html_follows_children_across_moves() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const source = document.createElement('div');
        source.innerHTML = 'Count [N] <b title="A&amp;B">A &amp; B</b><br><!--note-->';
        const target = document.createElement('p');
        while (source.firstChild) target.appendChild(source.firstChild);
        console.log(source.innerHTML.length, target.innerHTML);
        target.innerHTML = target.innerHTML.replace('[N]', '<i>12</i>');
        console.log(target.querySelector('i').textContent, target.childNodes.length);
    "#)]);
    assert_eq!(page.js_console().join(" "), "0 Count [N] <b title=\"A&amp;B\">A &amp; B</b><br><!--note--> 12 6");
}

#[test]
fn replace_child_retains_position_in_committed_dom() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main><b>First</b><i>Next</i><em>Last</em></main>");
    page.execute_js(&[String::from(r#"
        const root = document.querySelector("main");
        const p = document.createElement('p');
        p.textContent = 'New';
        root.replaceChild(p, root.firstChild);
        console.log(root.textContent);
    "#)]);
    assert_eq!(page.js_console().join(" "), "NewNextLast");
    let dom = page.dom().unwrap();
    let main = (0..dom.nodes.len()).find(|&n| dom.has_tag_name(n, "main")).unwrap();
    assert_eq!(dom.text_content(main), "NewNextLast");
    page.execute_js(&[String::from(r#"
        const box = document.querySelector("main");
        box.replaceChild(box.lastChild, box.firstChild);
    "#)]);
    assert_eq!(page.dom().unwrap().text_content(main), "LastNext");
}

#[test]
fn element_keys_expose_only_expando_properties() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const list = document.createElement('ul');
        list.innerHTML = '<li>Hi</li>';
        const copy = list.firstChild.cloneNode(true);
        list.appendChild(copy);
        copy.id = 'item';
        const main = document.querySelector('main');
        main.appendChild(list);
        console.log(Object.keys(main).length, Object.keys(list).length, Object.keys(copy).length);
        copy.extra = 7;
        console.log(JSON.stringify({item:copy}), copy.parentNode===list, copy.textContent);
    "#)]);
    assert_eq!(page.js_console().join(" "), "0 0 0 {\"item\":{\"extra\":7}} true Hi");
}

#[test]
fn adjacent_elements_update_detached_order_before_connection() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const group = document.createElement('section');
        group.innerHTML = '<p>c</p><aside>f</aside>';
        const p = group.firstChild;
        function add(pos, letter) {
            const node = document.createElement('span');
            node.textContent = letter;
            return p.insertAdjacentElement(pos, node) === node;
        }
        console.log(add("beforeBegin", "a"), add("afterEnd", "e"),
                    add("afterBegin", "b"), add("beforeEnd", "d"));
        console.log(group.textContent, p.nextSibling.textContent, p.previousSibling.textContent);
        console.log(group.insertAdjacentElement("afterend", document.createElement("b")) === null);
        document.querySelector("main").appendChild(group);
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true true true abcdef e a true");
    assert_eq!(page.dom().unwrap().text_content(0), "abcdef");
}

#[test]
fn parsed_nested_templates_own_their_inert_fragments() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const t = document.createElement('template');
        t.innerHTML = '<div><template> A<!--slot--><em>word</em></template></div>';
        const nested = t.content.querySelector('template');
        const f = nested.content;
        console.log(nested.childNodes.length, f.childNodes.length, f.firstChild.nodeType,
                    f.firstChild.parentNode === f, f instanceof DocumentFragment);
        f.appendChild(document.createElement('b'));
        const copied = document.importNode(t.content, true).querySelector('template');
        console.log(copied.content.lastChild.tagName, copied.content.childNodes[1].nodeType,
                    copied.childNodes.length, copied.content !== f);
    "#)]);
    assert_eq!(page.js_console().join(" "), "0 3 3 true true B 8 0 true");
}
