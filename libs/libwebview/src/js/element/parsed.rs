//! DOMParser creates an inert document. Keep nodes in a DOM arena and expose
//! only the handles the script actually touches. The weak cache ensures stable
//! identity while allowing both wrappers and the document to be reclaimed.
use super::super::DomBridge;
use super::{arg_string, get_bridge, make_array, native_fn, selector, DomMutation};
use crate::dom::{Dom, NodeType, Tag};
use alloc::{
    collections::BTreeMap,
    rc::{Rc, Weak},
    string::String,
    vec::Vec,
};
use core::cell::RefCell;
use libjs::{
    value::{JsObject, Property},
    JsValue, Vm,
};

/// Prototypes with the members of all other nodes, and of all elements.
pub(in crate::js) type NodeMembers = Rc<[Rc<RefCell<JsObject>>; 2]>;

pub(in crate::js) struct ParsedDocument {
    owner: Weak<RefCell<JsObject>>,
    dom: Dom,
    wrappers: BTreeMap<usize, Weak<RefCell<JsObject>>>,
    members: NodeMembers,
}

fn install_accessors(obj: &mut JsObject, names: &[&str]) {
    let getter = native_fn("get node", get);
    for &name in names {
        obj.properties
            .insert(name.into(), Property::accessor(Some(getter.clone()), None));
    }
}

fn install_queries(obj: &mut JsObject) {
    obj.set(
        "getElementsByTagName".into(),
        native_fn("getElementsByTagName", |vm, args| {
            let argument = arg_string(vm, args, 0);
            by_tag(vm, &argument).unwrap_or_else(|| make_array(Vec::new()))
        }),
    );
    obj.set(
        "querySelector".into(),
        native_fn("querySelector", |vm, args| query(vm, args, false, false)),
    );
    obj.set(
        "querySelectorAll".into(),
        native_fn("querySelectorAll", |vm, args| query(vm, args, true, false)),
    );
}

pub(in crate::js) fn create_html_document(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let owner = parse(vm, "<html><head></head><body></body></html>");
    let title = if args.is_empty() {
        String::new()
    } else {
        arg_string(vm, args, 0)
    };
    if !args.is_empty() {
        let Some((key, _)) = lookup(&owner) else {
            return owner;
        };
        if let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) {
            if let Some(head) =
                (0..doc.dom.nodes.len()).find(|&n| doc.dom.tag(n) == Some(Tag::Head))
            {
                let node = doc.dom.add_node(
                    NodeType::Element {
                        tag: Tag::Title,
                        attrs: Vec::new(),
                    },
                    Some(head),
                );
                doc.dom.add_node(NodeType::Text(title.clone()), Some(node));
            }
        }
    }
    owner.set_property("title".into(), JsValue::String(title.into()));
    owner
}

pub(super) fn parse(vm: &mut Vm, source: &str) -> JsValue {
    let bases = ["Node", "HTMLElement"].map(|name| match vm.get_global(name) {
        JsValue::Function(constructor) => constructor.borrow().prototype.clone(),
        _ => None,
    });
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Null;
    };
    bridge.parsed_docs.retain(|_, d| d.owner.strong_count() > 0);
    let mut doc = JsObject::new();
    doc.set("nodeType".into(), JsValue::Number(9.));
    doc.set("defaultView".into(), JsValue::Null);
    doc.set(
        "hasChildNodes".into(),
        native_fn("hasChildNodes", super::has_child_nodes),
    );
    doc.set(
        "createNodeIterator".into(),
        native_fn("createNodeIterator", super::super::node_iterator::create),
    );
    doc.set(
        "createElement".into(),
        native_fn("createElement", create_element),
    );
    doc.set(
        "getElementById".into(),
        native_fn("getElementById", |vm, args| query(vm, args, false, true)),
    );
    install_accessors(
        &mut doc,
        &[
            "body",
            "head",
            "documentElement",
            "firstChild",
            "children",
            "childNodes",
        ],
    );
    install_queries(&mut doc);
    let owner = Rc::new(RefCell::new(doc));
    let members = bridge
        .element_wrappers
        .parsed_members(|| {
            let [node, element] = bases;
            Rc::new([(false, node), (true, element)].map(|(is_element, base)| {
                let mut members = node_members(is_element);
                members.prototype = base;
                Rc::new(RefCell::new(members))
            }))
        });
    bridge.parsed_docs.insert(
        Rc::as_ptr(&owner) as usize,
        ParsedDocument {
            owner: Rc::downgrade(&owner),
            dom: crate::html::parse(source),
            wrappers: BTreeMap::new(),
            members,
        },
    );
    JsValue::Object(owner)
}

fn lookup(target: &JsValue) -> Option<(usize, Option<usize>)> {
    let (doc, id) = match target.get_property("__parsedIndex") {
        JsValue::Number(id) => (target.get_property("ownerDocument"), Some(id as usize)),
        _ => (target.clone(), None),
    };
    let JsValue::Object(owner) = doc else {
        return None;
    };
    Some((Rc::as_ptr(&owner) as usize, id))
}

fn node_members(is_element: bool) -> JsObject {
    let mut obj = JsObject::new();
    obj.set(
        "hasChildNodes".into(),
        native_fn("hasChildNodes", super::has_child_nodes),
    );
    obj.set("remove".into(), native_fn("remove", remove));
    obj.set("cloneNode".into(), native_fn("cloneNode", clone_node));
    obj.set("contains".into(), native_fn("contains", contains));
    install_accessors(
        &mut obj,
        &[
            "parentNode",
            "parentElement",
            "childNodes",
            "firstChild",
            "lastChild",
            "nextSibling",
            "previousSibling",
            "isConnected",
            "textContent",
        ],
    );
    if is_element {
        install_accessors(
            &mut obj,
            &[
                "children",
                "firstElementChild",
                "lastElementChild",
                "nextElementSibling",
                "previousElementSibling",
                "outerHTML",
                "attributes",
            ],
        );
        obj.properties.insert(
            "innerHTML".into(),
            Property::accessor(
                Some(native_fn("get innerHTML", get)),
                Some(native_fn("set innerHTML", set_inner_html)),
            ),
        );
        obj.properties.insert(
            "style".into(),
            Property::accessor(Some(native_fn("get style", style)), None),
        );
        obj.properties.insert(
            "classList".into(),
            Property::accessor(
                Some(native_fn("get classList", |vm, _| {
                    let class = get_attr(vm, &[JsValue::String("class".into())]);
                    let class = if class.is_null() { String::new() } else { class.to_js_string() };
                    super::super::classlist::make_class_list(vm, -9999, &class)
                })),
                None,
            ),
        );
        obj.set("matches".into(), native_fn("matches", |vm, args| {
            JsValue::Bool(nearest(vm, args, false).is_some())
        }));
        obj.set("closest".into(), native_fn("closest", |vm, args| {
            nearest(vm, args, true).unwrap_or(JsValue::Null)
        }));
        obj.set("appendChild".into(), native_fn("appendChild", append_child));
        install_queries(&mut obj);
        obj.set("getAttribute".into(), native_fn("getAttribute", get_attr));
        obj.set(
            "getAttributeNode".into(),
            native_fn("getAttributeNode", get_attr_node),
        );
        obj.set(
            "hasAttribute".into(),
            native_fn("hasAttribute", |vm, args| {
                JsValue::Bool(!get_attr(vm, args).is_null())
            }),
        );
        obj.set(
            "removeAttribute".into(),
            native_fn("removeAttribute", |vm, args| modify_attr(vm, args, false)),
        );
        obj.set(
            "setAttribute".into(),
            native_fn("setAttribute", |vm, args| modify_attr(vm, args, true)),
        );
        obj.set("removeChild".into(), native_fn("removeChild", remove_child));
    }
    obj
}

fn contains(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (Some((key, Some(root))), Some((other, Some(id)))) =
        (lookup(&vm.current_this), args.first().and_then(lookup))
    else {
        return JsValue::Bool(false);
    };
    let doc = get_bridge(vm).and_then(|b| b.parsed_docs.get(&key));
    JsValue::Bool(key == other && doc.is_some_and(|doc| doc.ancestors(id).any(|id| id == root)))
}

/// The element itself, or its closest ancestor, that a selector matches.
fn nearest(vm: &mut Vm, args: &[JsValue], ancestors: bool) -> Option<JsValue> {
    let (key, id) = lookup(&vm.current_this)?;
    let query = arg_string(vm, args, 0);
    let doc = get_bridge(vm)?.parsed_docs.get_mut(&key)?;
    let found = doc
        .ancestors(id?)
        .take(if ancestors { usize::MAX } else { 1 })
        .find(|&id| doc.dom.tag(id).is_some() && selector::matches_selector(&doc.dom, id, &query))?;
    Some(doc.node(found))
}

fn style(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    let known = super::inline_style::cached(&owner);
    if known.is_object() {
        return known;
    }
    let source = get_attr(vm, &[JsValue::String("style".into())]);
    let view = super::make_css_style_declaration(vm, -9999);
    owner.set_hidden_property("\0inlineStyle".into(), view.clone());
    if let JsValue::String(source) = source {
        super::inline_style::refresh(&owner, &source);
    }
    view
}

impl ParsedDocument {
    /// A node followed by its ancestors.
    fn ancestors(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        core::iter::successors(Some(id), |&id| self.dom.nodes.get(id)?.parent)
    }

    fn node(&mut self, id: usize) -> JsValue {
        if let Some(obj) = self.wrappers.get(&id).and_then(Weak::upgrade) {
            return JsValue::Object(obj);
        }
        let Some(owner) = self.owner.upgrade() else {
            return JsValue::Null;
        };
        let Some(node) = self.dom.nodes.get(id) else {
            return JsValue::Null;
        };
        let is_element = matches!(node.node_type, NodeType::Element { .. });
        let mut obj = JsObject::new();
        obj.prototype = Some(self.members[usize::from(is_element)].clone());
        obj.set_hidden("__parsedIndex".into(), JsValue::Number(id as f64));
        obj.set("ownerDocument".into(), JsValue::Object(owner));
        match &node.node_type {
            NodeType::Element { tag, .. } => {
                let name = self
                    .dom
                    .raw_tag_name(id)
                    .unwrap_or(tag.tag_name())
                    .to_ascii_uppercase();
                obj.set("nodeType".into(), JsValue::Number(1.));
                obj.set("tagName".into(), JsValue::String(name.clone().into()));
                let svg = crate::inline_svg::element_name(&name).filter(|_| {
                    self.ancestors(id).any(|id| self.dom.tag(id) == Some(Tag::Svg))
                });
                let (space, local) = match svg {
                    Some(name) => ("http://www.w3.org/2000/svg", String::from(name)),
                    None => ("http://www.w3.org/1999/xhtml", name.to_ascii_lowercase()),
                };
                obj.set("namespaceURI".into(), JsValue::String(space.into()));
                obj.set("localName".into(), JsValue::String(local.into()));
                obj.set("nodeName".into(), JsValue::String(name.into()));
                for (property, attr) in [("id", "id"), ("className", "class")] {
                    obj.set(
                        property.into(),
                        JsValue::String(self.dom.attr(id, attr).unwrap_or("").into()),
                    );
                }
            }
            NodeType::Comment(text) => {
                obj.set("nodeType".into(), JsValue::Number(8.));
                obj.set("nodeName".into(), JsValue::String("#comment".into()));
                obj.set("data".into(), JsValue::String(text.clone().into()));
                obj.set("nodeValue".into(), JsValue::String(text.clone().into()));
            }
            NodeType::Text(text) => {
                obj.set("nodeType".into(), JsValue::Number(3.));
                obj.set("nodeName".into(), JsValue::String("#text".into()));
                obj.set("data".into(), JsValue::String(text.clone().into()));
                obj.set("nodeValue".into(), JsValue::String(text.clone().into()));
            }
        }
        let handle = Rc::new(RefCell::new(obj));
        self.wrappers.insert(id, Rc::downgrade(&handle));
        JsValue::Object(handle)
    }
}

fn create_element(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((key, None)) = lookup(&vm.current_this) else {
        return JsValue::Null;
    };
    let name = arg_string(vm, args, 0).to_ascii_lowercase();
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) else {
        return JsValue::Null;
    };
    let tag = Tag::from_str(&name);
    let id = doc.dom.add_node(
        NodeType::Element {
            tag,
            attrs: Vec::new(),
        },
        None,
    );
    doc.node(id)
}

// A clone belongs to the inert document until it is explicitly adopted.
// Copy node data only, leaving wrappers, event listeners and the source
// tree untouched. Iterate rather than recursing through untrusted markup.
fn clone_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((key, Some(root))) = lookup(&vm.current_this) else {
        return super::el_clone_node(vm, args);
    };
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) else {
        return JsValue::Null;
    };
    let Some(original) = doc.dom.nodes.get(root) else {
        return JsValue::Null;
    };
    let copy = doc.dom.add_node(original.node_type.clone(), None);
    if args.first().is_some_and(JsValue::to_boolean) {
        let mut pending = alloc::vec![(root, copy)];
        while let Some((source, dest)) = pending.pop() {
            for index in 0..doc.dom.nodes[source].children.len() {
                let id = doc.dom.nodes[source].children[index];
                let node = doc.dom.nodes[id].node_type.clone();
                let child = doc.dom.add_node(node, Some(dest));
                if !doc.dom.nodes[id].children.is_empty() {
                    pending.push((id, child));
                }
            }
        }
    }
    doc.node(copy)
}

fn append_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((key, Some(parent))) = lookup(&vm.current_this) else {
        return JsValue::Null;
    };
    let Some(child) = args.first() else {
        return JsValue::Null;
    };
    let Some((other, Some(id))) = lookup(child) else {
        return JsValue::Null;
    };
    if key != other {
        return JsValue::Null;
    }
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) else {
        return JsValue::Null;
    };
    doc.dom.append_child(parent, id);
    child.clone()
}

fn set_inner_html(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((key, Some(id))) = lookup(&vm.current_this) else {
        return JsValue::Undefined;
    };
    let html = arg_string(vm, args, 0);
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) else {
        return JsValue::Undefined;
    };
    for child in doc.dom.nodes[id].children.clone() {
        doc.dom.remove_child(id, child);
    }
    if !html.is_empty() {
        doc.dom
            .adopt_children_from(id, &crate::html::parse_fragment(&html));
    }
    JsValue::Undefined
}

fn modify_attr(vm: &mut Vm, args: &[JsValue], set: bool) -> JsValue {
    if let Some((key, Some(id))) = lookup(&vm.current_this) {
        let name = arg_string(vm, args, 0);
        let value = if set { arg_string(vm, args, 1) } else { String::new() };
        if let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) {
            if set {
                doc.dom.set_attr(id, &name, &value);
            } else {
                doc.dom.remove_attr(id, &name);
            }
        }
    }
    JsValue::Undefined
}

fn remove(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if let Some((key, Some(id))) = lookup(&vm.current_this) {
        if let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) {
            if let Some(parent) = doc.dom.nodes[id].parent {
                doc.dom.remove_child(parent, id);
            }
        }
    }
    JsValue::Undefined
}

fn remove_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(child) = args.first() else {
        return JsValue::Null;
    };
    if let (Some((key, Some(parent))), Some((other, Some(id)))) =
        (lookup(&vm.current_this), lookup(child))
    {
        if key == other {
            if let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) {
                if doc.dom.nodes[id].parent == Some(parent) {
                    doc.dom.remove_child(parent, id);
                    return child.clone();
                }
            }
        }
    }
    JsValue::Null
}

fn attr_node(a: &crate::dom::Attr, owner: &JsValue) -> JsValue {
    let attr = JsValue::new_object();
    for name in ["name", "nodeName", "localName"] {
        attr.set_property(name.into(), JsValue::String(a.name.clone().into()));
    }
    for name in ["value", "nodeValue", "textContent"] {
        attr.set_property(name.into(), JsValue::String(a.value.clone().into()));
    }
    attr.set_property("nodeType".into(), JsValue::Number(2.));
    attr.set_property("namespaceURI".into(), JsValue::Null);
    attr.set_property("ownerElement".into(), owner.clone());
    attr
}

fn get_attr_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    let Some((key, Some(id))) = lookup(&owner) else {
        return JsValue::Null;
    };
    let name = arg_string(vm, args, 0);
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get(&key)) else {
        return JsValue::Null;
    };
    let NodeType::Element { attrs, .. } = &doc.dom.nodes[id].node_type else {
        return JsValue::Null;
    };
    attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&name))
        .map_or(JsValue::Null, |a| attr_node(a, &owner))
}

fn get_attr(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((key, Some(id))) = lookup(&vm.current_this) else {
        return JsValue::Null;
    };
    let name = arg_string(vm, args, 0);
    get_bridge(vm)
        .and_then(|b| b.parsed_docs.get(&key))
        .and_then(|doc| doc.dom.attr(id, &name))
        .map_or(JsValue::Null, |v| JsValue::String(v.into()))
}

fn get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some((key, id)) = lookup(&vm.current_this) else {
        return JsValue::Null;
    };
    let owner = vm.current_this.clone();
    let name = vm.current_property_name.clone();
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) else {
        return JsValue::Null;
    };
    let Some(id) = id else {
        return match name.as_str() {
            "children" | "childNodes" => make_array(alloc::vec![doc.node(0)]),
            "body" | "head" => {
                let tag = if name == "body" { Tag::Body } else { Tag::Head };
                (0..doc.dom.nodes.len())
                    .find(|&n| doc.dom.tag(n) == Some(tag))
                    .map_or(JsValue::Null, |n| doc.node(n))
            }
            _ => doc.node(0),
        };
    };
    let Some(node) = doc.dom.nodes.get(id) else {
        return JsValue::Null;
    };
    match name.as_str() {
        "parentNode" | "parentElement" => node.parent.map_or(JsValue::Null, |p| doc.node(p)),
        "textContent" => JsValue::String(doc.dom.text_content(id).into()),
        "isConnected" => JsValue::Bool(doc.ancestors(id).any(|id| id == 0)),
        "nextSibling" | "previousSibling" | "nextElementSibling" | "previousElementSibling" => {
            let Some(parent) = node.parent else { return JsValue::Null };
            let siblings = &doc.dom.nodes[parent].children;
            let Some(at) = siblings.iter().position(|&child| child == id) else {
                return JsValue::Null;
            };
            let fits = |&id: &usize| !name.contains("Element") || doc.dom.tag(id).is_some();
            let found = if name.starts_with("next") {
                siblings[at + 1..].iter().copied().find(fits)
            } else {
                siblings[..at].iter().rev().copied().find(fits)
            };
            found.map_or(JsValue::Null, |id| doc.node(id))
        }
        "outerHTML" => {
            let mut html = String::new();
            super::markup::serialize(&doc.dom, id, &mut html);
            JsValue::String(html.into())
        }
        "attributes" => {
            let NodeType::Element { attrs, .. } = &node.node_type else {
                return JsValue::Null;
            };
            make_array(attrs.iter().map(|a| attr_node(a, &owner)).collect())
        }
        "innerHTML" => {
            JsValue::String(super::markup::contents(&doc.dom, id).into())
        }
        _ => {
            let mut ids = node.children.clone();
            if name == "children" || name.contains("Element") {
                ids.retain(|&child| doc.dom.tag(child).is_some());
            }
            if name.starts_with("first") {
                ids.first().map_or(JsValue::Null, |&i| doc.node(i))
            } else if name.starts_with("last") {
                ids.last().map_or(JsValue::Null, |&i| doc.node(i))
            } else {
                make_array(ids.into_iter().map(|n| doc.node(n)).collect())
            }
        }
    }
}

/// A saved Document method may be applied to another document. Resolve
/// the traversal root from the receiver rather than the running script.
pub(in crate::js) fn by_tag(vm: &mut Vm, name: &str) -> Option<JsValue> {
    let (key, root) = lookup(&vm.current_this)?;
    let doc = get_bridge(vm)?.parsed_docs.get_mut(&key)?;
    let ids: Vec<_> = selector::tree_order(&doc.dom, root.unwrap_or(0), false)
        .skip(usize::from(root.is_some()))
        .filter(|&id| {
            doc.dom.tag(id).is_some_and(|tag| {
                name == "*"
                    || doc
                        .dom
                        .raw_tag_name(id)
                        .unwrap_or(tag.tag_name())
                        .eq_ignore_ascii_case(name)
            })
        })
        .collect();
    Some(make_array(ids.into_iter().map(|id| doc.node(id)).collect()))
}

fn query(vm: &mut Vm, args: &[JsValue], all: bool, by_id: bool) -> JsValue {
    let Some((key, root)) = lookup(&vm.current_this) else {
        return JsValue::Null;
    };
    let selector = arg_string(vm, args, 0);
    let Some(doc) = get_bridge(vm).and_then(|b| b.parsed_docs.get_mut(&key)) else {
        return JsValue::Null;
    };
    let ids = selector::query_nodes(&doc.dom, root, &selector, all, by_id);
    if all {
        make_array(ids.into_iter().map(|n| doc.node(n)).collect())
    } else {
        ids.first().map_or(JsValue::Null, |&i| doc.node(i))
    }
}

/// Move the subtree in preorder. No JS objects are allocated for descendants
/// that the caller did not inspect before transferring them.
pub(super) fn adopt(vm: &mut Vm, arg: &JsValue) -> bool {
    let mut handles = Vec::new();
    if !get_bridge(vm).is_some_and(|bridge| transfer(bridge, arg, &mut handles)) {
        return false;
    }
    // Handles the script already holds become ordinary nodes of the page.
    for (id, handle) in handles {
        if let JsValue::Object(node) = super::make_element(vm, id) {
            let mut node = node.borrow().clone();
            let mut target = handle.borrow_mut();
            for (name, property) in target.properties.iter() {
                let own = matches!(name.as_str(), "id" | "className" | "data" | "nodeValue" | "__parsedIndex");
                if !own && !node.properties.contains_key(name) {
                    node.properties.insert(name.clone().into(), property.clone());
                }
            }
            node.properties.remove("\0inlineStyle");
            node.invalidate_shape();
            *target = node;
        }
        if let Some(bridge) = get_bridge(vm) {
            bridge.element_wrappers.insert(id, JsValue::Object(handle));
        }
    }
    true
}

fn transfer(
    bridge: &mut DomBridge,
    arg: &JsValue,
    handles: &mut Vec<(i64, Rc<RefCell<JsObject>>)>,
) -> bool {
    let Some((key, Some(root))) = lookup(arg) else {
        return false;
    };
    let Some(doc) = bridge.parsed_docs.get(&key) else {
        return false;
    };
    let Some(handle) = doc.wrappers.get(&root).and_then(Weak::upgrade) else {
        return false;
    };
    if !arg.strict_eq(&JsValue::Object(handle)) {
        return false;
    }
    let mut doc = bridge.parsed_docs.remove(&key).unwrap();
    if let Some(parent) = doc.dom.nodes[root].parent {
        doc.dom.remove_child(parent, root);
    }
    let mut pending = alloc::vec![(root, None)];
    while let Some((index, parent)) = pending.pop() {
        let node = &doc.dom.nodes[index];
        let virtual_id = bridge.alloc_virtual_id();
        if let Some(obj) = doc.wrappers.remove(&index).and_then(|v| v.upgrade()) {
            handles.push((virtual_id, obj));
        }
        let (name, values, text) = match &node.node_type {
            NodeType::Element { tag, attrs } => (
                doc.dom.raw_tag_name(index).unwrap_or(tag.tag_name()).to_ascii_uppercase(),
                attrs.iter().map(|a| (a.name.clone(), a.value.clone())).collect(),
                String::new(),
            ),
            NodeType::Comment(text) => ("#comment".into(), Vec::new(), text.clone()),
            NodeType::Text(text) => ("#text".into(), Vec::new(), text.clone()),
        };
        bridge.virtual_nodes.push(super::super::VirtualNode {
            id: virtual_id,
            tag: name,
            attrs: values,
            text_content: text,
            child_ids: Vec::new(),
            parent_id: parent,
        });
        match &node.node_type {
            NodeType::Element { tag, attrs } => {
                let tag = doc.dom.raw_tag_name(index).unwrap_or(tag.tag_name()).into();
                bridge
                    .mutations
                    .push(DomMutation::CreateElement { virtual_id, tag });
                for attr in attrs {
                    bridge.mutations.push(DomMutation::SetAttribute {
                        node_id: virtual_id,
                        name: attr.name.clone(),
                        value: attr.value.clone(),
                    });
                }
                for &child in node.children.iter().rev() {
                    pending.push((child, Some(virtual_id)));
                }
            }
            NodeType::Comment(text) => bridge.mutations.push(DomMutation::CreateComment {
                virtual_id,
                text: text.clone(),
            }),
            NodeType::Text(text) => bridge.mutations.push(DomMutation::CreateTextNode {
                virtual_id,
                text: text.clone(),
            }),
        }
        if let Some(parent_id) = parent {
            if let Some(node) = bridge.get_virtual_mut(parent_id) {
                node.child_ids.push(virtual_id);
            }
            bridge.mutations.push(DomMutation::AppendChild {
                parent_id,
                child_id: virtual_id,
            });
        }
    }
    bridge.parsed_docs.insert(key, doc);
    true
}

#[test]
fn inert_styles_can_be_cloned_and_adopted_after_their_content() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<html><head></head><body><main></main></body></html>");
    page.execute_js(&[String::from(r#"
        const doc=new DOMParser().parseFromString(
            '<style id="rule">#tip{display:none}</style><div><span id="tip">tip</span></div>', 'text/html');
        document.querySelector('main').appendChild(doc.querySelector('div'));
        const style=doc.querySelector('style');
        const shallow=style.cloneNode(), deep=style.cloneNode(true);
        globalThis.pass=shallow.id==='rule' && shallow.textContent==='' &&
            deep!==style && deep.parentNode===null && deep.ownerDocument===doc &&
            deep.firstChild!==style.firstChild && deep.textContent===style.textContent &&
            doc.querySelectorAll('style').length===1;
        document.head.appendChild(deep);
    "#)]);
    assert!(page.js_runtime.engine.vm().get_global("pass").to_boolean());
    page.relayout();
    let dom = page.dom().unwrap();
    let style = selector::find_first(dom, "head > style").unwrap();
    assert_eq!(dom.text_content(style), "#tip{display:none}");
    let tip = selector::find_first(dom, "main #tip").unwrap();
    assert_eq!(page.resolved_style_ref(tip).unwrap().display, crate::style::Display::None);
}

#[test]
fn borrowed_tag_lookup_uses_the_receiving_document() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<body></body>");
    page.execute_js(&[alloc::string::String::from(r#"
        const doc=new DOMParser().parseFromString('<body><strong>hello</strong></body>', 'text/html');
        const get=document.getElementsByTagName;
        globalThis.pass=get.call(doc,'body')[0]===doc.body &&
            doc.getElementsByTagName('strong').length===1 && get.call(document,'strong').length===0;
    "#)]);
    assert!(page.js_runtime.engine.vm().get_global("pass").to_boolean());
}
