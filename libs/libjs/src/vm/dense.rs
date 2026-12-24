//! Array methods on arrays that have a value of their own at every index.
//! Reading them runs no script and never reaches the prototypes.

use super::native_array::{array_species_create, concat_define_result_index, concat_set_result_length, resolve_index};
use super::Vm;
use crate::value::{JsArray, JsValue};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

fn this_array(vm: &Vm) -> Option<Rc<RefCell<JsArray>>> {
    let JsValue::Array(array) = &vm.current_this else { return None };
    let own = array.borrow();
    // Indexed descriptors are kept among the named properties.
    (own.properties.is_empty() && own.elements.len() == own.length).then(|| array.clone())
}

/// Whether copies of this array are ordinary arrays. That takes the standard
/// constructor with the `Symbol.species` it came with.
pub(super) fn usual_species(vm: &Vm, array: &JsArray) -> bool {
    if !vm.plain_array(array) {
        return false;
    }
    let proto = vm.array_proto.borrow();
    let Some(JsValue::Function(constructor)) = proto.properties.get("constructor").map(|property| &property.value) else {
        return false;
    };
    let constructor = constructor.borrow();
    let Some((name, JsValue::Function(original))) = &vm.species_getter else { return false };
    constructor.prototype.as_ref().is_some_and(|own| Rc::ptr_eq(own, &vm.array_proto))
        && matches!(constructor.own_props.get(name), Some(JsValue::Function(getter)) if Rc::ptr_eq(getter, original))
}

/// Joins arrays without gaps and primitive values.
pub(super) fn concat(vm: &Vm, args: &[JsValue]) -> Option<JsValue> {
    let first = this_array(vm)?;
    if !usual_species(vm, &first.borrow()) {
        return None;
    }
    let mut count = first.borrow().length;
    for arg in args {
        count += match arg {
            JsValue::Array(array) => {
                let array = array.borrow();
                if array.elements.len() != array.length || !vm.plain_array(&array) {
                    return None;
                }
                array.length
            }
            JsValue::Object(_) | JsValue::Function(_) | JsValue::Empty => return None,
            _ => 1,
        };
    }
    let mut values = Vec::with_capacity(count);
    values.extend(first.borrow().elements.values().cloned());
    for arg in args {
        match arg {
            JsValue::Array(array) => values.extend(array.borrow().elements.values().cloned()),
            value => values.push(value.clone()),
        }
    }
    Some(JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(values)))))
}

/// A position argument whose conversion cannot run script.
fn index(value: Option<&JsValue>, missing: usize, len: usize) -> Option<usize> {
    match value {
        None | Some(JsValue::Undefined) => Some(missing),
        Some(JsValue::Number(number)) => Some(resolve_index(*number, len)),
        _ => None,
    }
}

/// Where `args[0]` is, searched from `args[1]` on. The outer None asks for
/// the general way.
pub(super) fn position(vm: &Vm, args: &[JsValue], same: impl Fn(&JsValue, &JsValue) -> bool) -> Option<Option<usize>> {
    let array = this_array(vm)?;
    let array = array.borrow();
    let from = index(args.get(1), 0, array.length)?;
    let wanted = args.first().unwrap_or(&JsValue::Undefined);
    let found = array.elements.values().skip(from).position(|value| same(value, wanted));
    Some(found.map(|at| at + from))
}

pub(super) fn slice(vm: &mut Vm, args: &[JsValue]) -> Option<JsValue> {
    let array = this_array(vm)?;
    let length = array.borrow().length;
    let start = index(args.first(), 0, length)?;
    let end = index(args.get(1), length, length)?;
    let count = end.saturating_sub(start);
    let source = JsValue::Array(array.clone());
    let Some(result) = array_species_create(vm, &source, count) else { return Some(JsValue::Undefined) };
    let values: Vec<_> = array.borrow().elements.range(start..start + count).map(|(&at, value)| (at, value.clone())).collect();
    if let JsValue::Array(copy) = &result {
        let mut copy = copy.borrow_mut();
        if values.len() == count && copy.elements.is_empty() && copy.properties.is_empty() {
            copy.replace_all(values.into_iter().map(|(_, value)| value).collect());
            drop(copy);
            return Some(result);
        }
    }
    for (at, value) in values {
        if !concat_define_result_index(vm, &result, at - start, value) {
            return Some(JsValue::Undefined);
        }
    }
    concat_set_result_length(&result, count);
    Some(result)
}
