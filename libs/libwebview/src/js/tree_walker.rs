//! TreeWalker (DOM Standard, section 6.2) over the live tree.
use alloc::{string::String, vec::Vec};
use libjs::{vm::native_fn, JsValue, Vm};

use super::element::{ensure_children, extract_node_id_pub, make_element, read_all_child_ids};
use super::read_node_type;

const ACCEPT: u32 = 1;
const REJECT: u32 = 2;
const SKIP: u32 = 3;

pub(super) fn create(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(root @ JsValue::Object(_)) = args.first() else {
        vm.pending_exception = Some(vm.make_type_error("TreeWalker requires a root node"));
        return JsValue::Undefined;
    };
    let mask = args.get(1).filter(|v| !v.is_undefined()).map_or(u32::MAX, |v| v.to_number() as i64 as u32);
    let walker = JsValue::new_object();
    walker.set_property("root".into(), root.clone());
    walker.set_property("currentNode".into(), root.clone());
    walker.set_property("whatToShow".into(), JsValue::Number(mask as f64));
    walker.set_property("filter".into(), args.get(2).cloned().unwrap_or(JsValue::Null));
    let methods: [(&str, fn(&mut Vm, &[JsValue]) -> JsValue); 7] = [
        ("nextNode", next_node),
        ("previousNode", previous_node),
        ("parentNode", parent_node),
        ("firstChild", |vm, _| child(vm, "firstChild", "nextSibling")),
        ("lastChild", |vm, _| child(vm, "lastChild", "previousSibling")),
        ("nextSibling", |vm, _| sibling(vm, "nextSibling", "firstChild")),
        ("previousSibling", |vm, _| sibling(vm, "previousSibling", "lastChild")),
    ];
    for (name, method) in methods {
        walker.set_property(name.into(), native_fn(name, method));
    }
    walker
}

/// Ask `whatToShow` and the filter of the page.
fn verdict(vm: &mut Vm, walker: &JsValue, node: &JsValue, kind: u32) -> u32 {
    let mask = walker.get_property("whatToShow").to_number() as u32;
    if !(1..=32).contains(&kind) || mask & (1 << (kind - 1)) == 0 {
        return SKIP;
    }
    let filter = walker.get_property("filter");
    if matches!(filter, JsValue::Undefined | JsValue::Null) {
        return ACCEPT;
    }
    let callback = if filter.is_function() {
        filter.clone()
    } else {
        vm.get_property_invoking_getter(&filter, "acceptNode")
    };
    match vm.call_value(&callback, core::slice::from_ref(node), filter).to_number() as u32 {
        ACCEPT => ACCEPT,
        REJECT => REJECT,
        _ => SKIP,
    }
}

fn judge(vm: &mut Vm, walker: &JsValue, node: &JsValue) -> u32 {
    let kind = vm.get_property_invoking_getter(node, "nodeType").to_number() as u32;
    verdict(vm, walker, node, kind)
}

fn arrive(walker: &JsValue, node: JsValue) -> JsValue {
    walker.set_property("currentNode".into(), node.clone());
    node
}

fn children(vm: &mut Vm, node: &JsValue) -> Vec<i64> {
    ensure_children(vm, node);
    if let JsValue::Array(list) = vm.get_property_invoking_getter(node, "childNodes") {
        return list.borrow().elements.values().map(extract_node_id_pub).collect();
    }
    let id = extract_node_id_pub(node);
    read_all_child_ids(vm, id)
}

fn changes(vm: &mut Vm) -> f64 {
    super::get_bridge(vm).map_or(0, |bridge| bridge.mutations.len()) as f64
}

/// Everything after the current node is kept as the ids still to visit, the
/// next one last. Wrappers are only made for nodes the page asked for.
fn next_node(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let walker = vm.current_this.clone();
    let current = walker.get_property("currentNode");
    let revision = changes(vm);
    let kept = walker.get_property("__pending");
    let pending = match kept {
        JsValue::Array(list) if walker.get_property("__cursor").strict_eq(&current)
            && walker.get_property("__revision").to_number() == revision => list,
        _ => {
            let ids = remaining(vm, &walker, &current);
            let list = JsValue::new_array(ids.into_iter().map(|id| JsValue::Number(id as f64)).collect());
            walker.set_hidden_property("__pending".into(), list.clone());
            walker.set_hidden_property("__cursor".into(), current);
            walker.set_hidden_property("__revision".into(), JsValue::Number(revision));
            let JsValue::Array(list) = list else { return JsValue::Null };
            list
        }
    };
    loop {
        let popped = {
            let mut list = pending.borrow_mut();
            let last = list.elements.len().checked_sub(1);
            last.and_then(|last| list.elements.remove(&last))
        };
        let Some(id) = popped.map(|id| id.to_number() as i64) else {
            // The current node stays where it is; ask again from there.
            walker.set_hidden_property("__cursor".into(), JsValue::Undefined);
            return JsValue::Null;
        };
        let kind = read_node_type(vm, id) as u32;
        let mask = walker.get_property("whatToShow").to_number() as u32;
        let shown = (1..=32).contains(&kind) && mask & (1 << (kind - 1)) != 0;
        let node = if shown { make_element(vm, id) } else { JsValue::Null };
        let result = if shown { verdict(vm, &walker, &node, kind) } else { SKIP };
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if result != REJECT && kind == 1 {
            let below = read_all_child_ids(vm, id);
            let mut list = pending.borrow_mut();
            for id in below.into_iter().rev() {
                let at = list.elements.len();
                list.elements.insert(at, JsValue::Number(id as f64));
            }
        }
        if result == ACCEPT {
            walker.set_hidden_property("__cursor".into(), node.clone());
            return arrive(&walker, node);
        }
    }
}

/// The ids following `current` in tree order, without their descendants.
fn remaining(vm: &mut Vm, walker: &JsValue, current: &JsValue) -> Vec<i64> {
    let root = walker.get_property("root");
    let mut levels = Vec::new();
    let mut node = current.clone();
    while !node.strict_eq(&root) {
        let parent = vm.get_property_invoking_getter(&node, "parentNode");
        if !parent.is_object() {
            break;
        }
        let id = extract_node_id_pub(&node);
        let siblings = children(vm, &parent);
        let after = siblings.iter().position(|&other| other == id).map_or(siblings.len(), |at| at + 1);
        levels.push(siblings[after..].to_vec());
        node = parent;
    }
    let mut ids: Vec<i64> = levels.into_iter().rev().flat_map(|level| level.into_iter().rev()).collect();
    ids.extend(children(vm, current).into_iter().rev());
    ids
}

fn link(vm: &mut Vm, node: &JsValue, name: &str) -> Option<JsValue> {
    let found = vm.get_property_invoking_getter(node, name);
    (found.is_object() && vm.pending_exception.is_none()).then_some(found)
}

fn previous_node(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let walker = vm.current_this.clone();
    let root = walker.get_property("root");
    let mut node = walker.get_property("currentNode");
    while !node.strict_eq(&root) {
        let mut before = link(vm, &node, "previousSibling");
        while let Some(sibling) = before {
            node = sibling;
            let mut result = judge(vm, &walker, &node);
            while result != REJECT {
                let Some(last) = link(vm, &node, "lastChild") else { break };
                node = last;
                result = judge(vm, &walker, &node);
            }
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if result == ACCEPT {
                return arrive(&walker, node);
            }
            before = link(vm, &node, "previousSibling");
        }
        if node.strict_eq(&root) {
            break;
        }
        let Some(parent) = link(vm, &node, "parentNode") else { break };
        node = parent;
        if judge(vm, &walker, &node) == ACCEPT {
            return arrive(&walker, node);
        }
    }
    JsValue::Null
}

fn parent_node(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let walker = vm.current_this.clone();
    let root = walker.get_property("root");
    let mut node = walker.get_property("currentNode");
    while !node.strict_eq(&root) {
        let Some(parent) = link(vm, &node, "parentNode") else { break };
        node = parent;
        if judge(vm, &walker, &node) == ACCEPT {
            return arrive(&walker, node);
        }
    }
    JsValue::Null
}

fn child(vm: &mut Vm, first: &str, next: &str) -> JsValue {
    let walker = vm.current_this.clone();
    let root = walker.get_property("root");
    let current = walker.get_property("currentNode");
    let mut candidate = link(vm, &current, first);
    while let Some(mut node) = candidate {
        let result = judge(vm, &walker, &node);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if result == ACCEPT {
            return arrive(&walker, node);
        }
        if result == SKIP {
            if let Some(below) = link(vm, &node, first) {
                candidate = Some(below);
                continue;
            }
        }
        candidate = loop {
            if let Some(sibling) = link(vm, &node, next) {
                break Some(sibling);
            }
            match link(vm, &node, "parentNode") {
                Some(parent) if !parent.strict_eq(&root) && !parent.strict_eq(&current) => node = parent,
                _ => break None,
            }
        };
    }
    JsValue::Null
}

fn sibling(vm: &mut Vm, next: &str, inside: &str) -> JsValue {
    let walker = vm.current_this.clone();
    let root = walker.get_property("root");
    let mut node = walker.get_property("currentNode");
    if node.strict_eq(&root) {
        return JsValue::Null;
    }
    loop {
        let mut candidate = link(vm, &node, next);
        while let Some(found) = candidate {
            node = found;
            let result = judge(vm, &walker, &node);
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if result == ACCEPT {
                return arrive(&walker, node);
            }
            candidate = link(vm, &node, inside).filter(|_| result != REJECT);
            if candidate.is_none() {
                candidate = link(vm, &node, next);
            }
        }
        match link(vm, &node, "parentNode") {
            Some(parent) if !parent.strict_eq(&root) => node = parent,
            _ => return JsValue::Null,
        }
        if judge(vm, &walker, &node) == ACCEPT {
            return JsValue::Null;
        }
    }
}

#[test]
fn walks_comments_filters_and_live_changes() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_no_js("<main id=m><!--one--><b><!--two--><i>x</i></b><u><s></s></u></main>");
    page.execute_js(&[String::from(r#"
        const m = document.getElementById('m'), all = (w, f) => { const out = []; let n;
            while (n = w[f]()) out.push(n.data || n.nodeName); return out.join(); };
        console.log(all(document.createTreeWalker(m, NodeFilter.SHOW_COMMENT), 'nextNode'));
        const w = document.createTreeWalker(m, NodeFilter.SHOW_ELEMENT,
            n => n.nodeName === 'B' ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT);
        console.log(all(w, 'nextNode'), all(w, 'previousNode'), w.currentNode === m);
        const v = document.createTreeWalker(m, NodeFilter.SHOW_ELEMENT);
        console.log(v.firstChild().nodeName, v.nextSibling().nodeName, v.firstChild().nodeName, v.parentNode().nodeName);
        v.currentNode.append(document.createElement('em'));
        console.log(v.nextNode().nodeName, v.nextNode().nodeName, v.nextNode());
    "#)]);
    assert_eq!(page.js_console(), ["one,two", "U,S U,MAIN true", "B U S U", "S EM null"]);
}
