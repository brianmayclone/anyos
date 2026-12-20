//! Node ordering uses the live, non-composed tree, including pending moves.
use super::{extract_node_id, live_parent, read_all_child_ids};
use alloc::{collections::BTreeSet, rc::Rc, vec::Vec};
use libjs::{JsValue, Vm};

const DISCONNECTED: u8 = 1;
const PRECEDING: u8 = 2;
const FOLLOWING: u8 = 4;
const CONTAINS: u8 = 8;
const CONTAINED_BY: u8 = 16;
const IMPLEMENTATION_SPECIFIC: u8 = 32;

fn path(vm: &mut Vm, mut node: JsValue) -> Vec<JsValue> {
    let mut ancestors = Vec::new();
    let mut seen = BTreeSet::new();
    while let JsValue::Object(obj) = &node {
        if !seen.insert(Rc::as_ptr(obj)) {
            break;
        }
        let parent = if node.get_property("nodeType").to_number() == 10.0 {
            vm.get_global("document")
        } else {
            live_parent(vm, &node)
        };
        ancestors.push(node);
        node = parent;
    }
    ancestors.reverse();
    ancestors
}

fn disconnected(a: &JsValue, b: &JsValue) -> u8 {
    // Relative order between different trees is implementation-defined.
    // Use stable wrapper identity so repeated comparisons are antisymmetric.
    let order = match (a, b) {
        (JsValue::Object(x), JsValue::Object(y)) if Rc::as_ptr(x) < Rc::as_ptr(y) => FOLLOWING,
        _ => PRECEDING,
    };
    DISCONNECTED | IMPLEMENTATION_SPECIFIC | order
}

fn position(vm: &mut Vm, a: JsValue, b: JsValue) -> u8 {
    if a.strict_eq(&b) {
        return 0;
    }
    let left = path(vm, a);
    let right = path(vm, b);
    let common = left
        .iter()
        .zip(&right)
        .take_while(|(x, y)| x.strict_eq(y))
        .count();
    if common == 0 {
        return disconnected(&left[0], &right[0]);
    }
    let Some(a) = left.get(common) else {
        return FOLLOWING | CONTAINED_BY;
    };
    let Some(b) = right.get(common) else {
        return PRECEDING | CONTAINS;
    };
    let parent = &left[common - 1];
    if let JsValue::Array(nodes) = parent.get_property("childNodes") {
        for node in nodes.borrow().elements.values() {
            if node.strict_eq(a) {
                return FOLLOWING;
            }
            if node.strict_eq(b) {
                return PRECEDING;
            }
        }
    } else if parent.get_property("nodeType").to_number() == 9.0 {
        if a.get_property("nodeType").to_number() == 10.0 {
            return FOLLOWING;
        }
        if b.get_property("nodeType").to_number() == 10.0 {
            return PRECEDING;
        }
    } else {
        let first = extract_node_id(a);
        let second = extract_node_id(b);
        for id in read_all_child_ids(vm, extract_node_id(parent)) {
            if id == first {
                return FOLLOWING;
            }
            if id == second {
                return PRECEDING;
            }
        }
    }
    disconnected(a, b)
}

pub(super) fn compare(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let a = vm.current_this.clone();
    let b = args.first().cloned().unwrap_or(JsValue::Undefined);
    if [&a, &b]
        .iter()
        .any(|node| !node.is_object() || node.get_property("nodeType").is_undefined())
    {
        vm.throw_native(vm.make_type_error("compareDocumentPosition requires two nodes"));
        return JsValue::Undefined;
    }
    JsValue::Number(position(vm, a, b) as f64)
}
