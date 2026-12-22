//! Map and Set built-in objects.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::Vm;
use crate::collection::{self, Collection, Cursor, IterKind, Shared, Slot};
use crate::value::*;

const MAP_TAG: &str = "Map";
const SET_TAG: &str = "Set";

fn make_iterator(vm: &Vm, source: Shared, kind: IterKind) -> JsValue {
    let mut iterator = JsObject::with_tag("__iterator__");
    iterator.prototype = Some(vm.iterator_proto.clone());
    iterator.collection = Some(Slot::Cursor(Box::new(Cursor::new(source, kind))));
    JsValue::Object(Rc::new(RefCell::new(iterator)))
}

fn construct(vm: &mut Vm, name: &str, args: &[JsValue]) -> JsValue {
    let JsValue::Object(object) = vm.current_this.clone() else {
        let exc = vm.make_type_error(&alloc::format!("Constructor {name} requires 'new'"));
        vm.throw_native(exc);
        return JsValue::Undefined;
    };
    let storage = Shared::default();
    {
        // `this` was created by `new_object` with the correct prototype chain.
        let mut object = object.borrow_mut();
        object.internal_tag = Some(String::from(name));
        object.collection = Some(if name == MAP_TAG {
            Slot::Map(storage.clone())
        } else {
            Slot::Set(storage.clone())
        });
    }
    let Some(iterable) = args.first().filter(|value| !value.is_nullish()) else {
        return JsValue::Undefined;
    };
    for entry in collect_iterable_entries(vm, iterable) {
        if name == SET_TAG {
            storage.borrow_mut().set(entry.clone(), entry);
            continue;
        }
        if !matches!(entry, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
            let text = entry.to_js_string();
            let exc = vm.make_type_error(&alloc::format!("Iterator value {text} is not an entry object"));
            vm.throw_native(exc);
            break;
        }
        let key = vm.get_property_invoking_getter(&entry, "0");
        if vm.pending_exception.is_some() { break; }
        let value = vm.get_property_invoking_getter(&entry, "1");
        if vm.pending_exception.is_some() { break; }
        storage.borrow_mut().set(key, value);
    }
    JsValue::Undefined // Return undefined → new_object uses this
}

/// Collect all values from an iterable (Array, Set, Map, generator, etc.)
/// using the iterator protocol (Symbol.iterator → .next()).
fn collect_iterable_entries(vm: &mut Vm, iterable: &JsValue) -> Vec<JsValue> {
    // Fast path: if it's a plain Array, just clone elements directly.
    if let JsValue::Array(arr) = iterable {
        return arr.borrow().to_dense_vec();
    }
    // Generic iterable: use the VM's iterator protocol.
    let iter = vm.create_iterator(iterable);
    if vm.pending_exception.is_some() {
        return Vec::new();
    }
    // Push iterator onto stack for iter_next_mut.
    vm.stack.push(iter);
    let mut items = Vec::new();
    loop {
        let (val, has_more) = vm.iter_next_mut();
        if !has_more {
            break;
        }
        items.push(val);
        if vm.pending_exception.is_some() {
            break;
        }
    }
    vm.stack.pop(); // Remove iterator from stack.
    items
}

/// The storage of a genuine receiver, otherwise a TypeError is pending.
fn receiver(vm: &mut Vm, name: &str) -> Option<Shared> {
    if let JsValue::Object(object) = &vm.current_this {
        match &object.borrow().collection {
            Some(Slot::Map(storage)) if name == MAP_TAG => return Some(storage.clone()),
            Some(Slot::Set(storage)) if name == SET_TAG => return Some(storage.clone()),
            _ => {}
        }
    }
    let exc = vm.make_type_error(&alloc::format!("Incorrect {name} invocation"));
    vm.throw_native(exc);
    None
}

fn argument(args: &[JsValue], index: usize) -> JsValue {
    args.get(index).cloned().unwrap_or(JsValue::Undefined)
}

fn size(vm: &mut Vm, name: &str) -> JsValue {
    receiver(vm, name).map_or(JsValue::Undefined, |s| JsValue::Number(s.borrow().len() as f64))
}

fn has(vm: &mut Vm, name: &str, args: &[JsValue]) -> JsValue {
    receiver(vm, name).map_or(JsValue::Undefined, |s| JsValue::Bool(s.borrow().has(&argument(args, 0))))
}

fn delete(vm: &mut Vm, name: &str, args: &[JsValue]) -> JsValue {
    // The receiver clone must not look like an active iterator.
    if receiver(vm, name).is_none() { return JsValue::Undefined; }
    let JsValue::Object(object) = vm.current_this.clone() else { return JsValue::Undefined };
    let object = object.borrow();
    let storage = object.collection.as_ref().and_then(Slot::storage);
    JsValue::Bool(storage.is_some_and(|s| collection::delete(s, &argument(args, 0))))
}

fn clear(vm: &mut Vm, name: &str) -> JsValue {
    if receiver(vm, name).is_none() { return JsValue::Undefined; }
    let JsValue::Object(object) = vm.current_this.clone() else { return JsValue::Undefined };
    if let Some(storage) = object.borrow().collection.as_ref().and_then(Slot::storage) {
        collection::clear(storage);
    }
    JsValue::Undefined
}

fn iterate(vm: &mut Vm, name: &str, kind: IterKind) -> JsValue {
    match receiver(vm, name) {
        Some(storage) => make_iterator(vm, storage, kind),
        None => JsValue::Undefined,
    }
}

fn for_each(vm: &mut Vm, name: &str, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let Some(storage) = receiver(vm, name) else { return JsValue::Undefined };
    let callback = argument(args, 0);
    if !callback.is_function() {
        let exc = vm.make_type_error("forEach callback is not a function");
        vm.throw_native(exc);
        return JsValue::Undefined;
    }
    let mut position = 0;
    loop {
        // Entries added by the callback are visited as well.
        let found = storage.borrow().next_from(position);
        let Some((next, key, value)) = found else { break };
        position = next;
        vm.call_value(&callback, &[value, key, this.clone()], argument(args, 1));
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
        }
        if vm.pending_exception.is_some() { break; }
    }
    JsValue::Undefined
}

pub fn ctor_map(vm: &mut Vm, args: &[JsValue]) -> JsValue { construct(vm, MAP_TAG, args) }
pub fn map_size_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue { size(vm, MAP_TAG) }
pub fn map_has(vm: &mut Vm, args: &[JsValue]) -> JsValue { has(vm, MAP_TAG, args) }
pub fn map_delete(vm: &mut Vm, args: &[JsValue]) -> JsValue { delete(vm, MAP_TAG, args) }
pub fn map_clear(vm: &mut Vm, _args: &[JsValue]) -> JsValue { clear(vm, MAP_TAG) }
pub fn map_keys(vm: &mut Vm, _args: &[JsValue]) -> JsValue { iterate(vm, MAP_TAG, IterKind::Keys) }
pub fn map_values(vm: &mut Vm, _args: &[JsValue]) -> JsValue { iterate(vm, MAP_TAG, IterKind::Values) }
pub fn map_entries(vm: &mut Vm, _args: &[JsValue]) -> JsValue { iterate(vm, MAP_TAG, IterKind::Entries) }
pub fn map_for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue { for_each(vm, MAP_TAG, args) }

pub fn map_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    receiver(vm, MAP_TAG)
        .and_then(|storage| storage.borrow().get(&argument(args, 0)))
        .unwrap_or(JsValue::Undefined)
}

pub fn map_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(storage) = receiver(vm, MAP_TAG) else { return JsValue::Undefined };
    storage.borrow_mut().set(argument(args, 0), argument(args, 1));
    vm.current_this.clone()
}

pub fn ctor_set(vm: &mut Vm, args: &[JsValue]) -> JsValue { construct(vm, SET_TAG, args) }
pub fn set_size_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue { size(vm, SET_TAG) }
pub fn set_has(vm: &mut Vm, args: &[JsValue]) -> JsValue { has(vm, SET_TAG, args) }
pub fn set_delete(vm: &mut Vm, args: &[JsValue]) -> JsValue { delete(vm, SET_TAG, args) }
pub fn set_clear(vm: &mut Vm, _args: &[JsValue]) -> JsValue { clear(vm, SET_TAG) }
pub fn set_values(vm: &mut Vm, _args: &[JsValue]) -> JsValue { iterate(vm, SET_TAG, IterKind::Keys) }
pub fn set_entries(vm: &mut Vm, _args: &[JsValue]) -> JsValue { iterate(vm, SET_TAG, IterKind::Entries) }
pub fn set_for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue { for_each(vm, SET_TAG, args) }

pub fn set_add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(storage) = receiver(vm, SET_TAG) else { return JsValue::Undefined };
    let value = argument(args, 0);
    if !storage.borrow().has(&value) {
        storage.borrow_mut().set(value.clone(), value);
    }
    vm.current_this.clone()
}

// ═══════════════════════════════════════════════════════════
// ES2025 Set methods
// ═══════════════════════════════════════════════════════════

/// `other` as a set. Set-like objects are read through their keys method.
fn other_set(vm: &mut Vm, args: &[JsValue]) -> Option<Collection> {
    let other = argument(args, 0);
    if let JsValue::Object(object) = &other {
        if let Some(Slot::Map(storage) | Slot::Set(storage)) = &object.borrow().collection {
            return Some(storage.borrow().clone());
        }
    }
    let mut result = Collection::default();
    let keys = vm.get_property_invoking_getter(&other, "keys");
    if !matches!(other, JsValue::Object(_)) || !keys.is_function() {
        let exc = vm.make_type_error("Argument is not a set-like object");
        vm.throw_native(exc);
        return None;
    }
    let iterator = vm.call_value(&keys, &[], other);
    loop {
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
        }
        if vm.pending_exception.is_some() { return None; }
        let (value, more) = vm.iter_next_for(&iterator);
        if !more { break; }
        result.set(value.clone(), value);
    }
    vm.pending_exception.is_none().then_some(result)
}

fn combine(vm: &mut Vm, args: &[JsValue], op: fn(Collection, Collection) -> Vec<JsValue>) -> JsValue {
    let Some(this) = receiver(vm, SET_TAG) else { return JsValue::Undefined };
    let Some(other) = other_set(vm, args) else { return JsValue::Undefined };
    let mut result = Collection::default();
    let own = this.borrow().clone();
    for value in op(own, other) {
        result.set(value.clone(), value);
    }
    let mut object = JsObject::with_tag(SET_TAG);
    object.collection = Some(Slot::Set(Rc::new(RefCell::new(result))));
    if let JsValue::Function(ctor) = vm.globals.borrow().get(SET_TAG) {
        object.prototype = ctor.borrow().prototype.clone();
    }
    JsValue::Object(Rc::new(RefCell::new(object)))
}

fn relate(vm: &mut Vm, args: &[JsValue], op: fn(&Collection, &Collection) -> bool) -> JsValue {
    let Some(this) = receiver(vm, SET_TAG) else { return JsValue::Undefined };
    let Some(other) = other_set(vm, args) else { return JsValue::Undefined };
    let related = op(&this.borrow(), &other);
    JsValue::Bool(related)
}

fn select(from: &Collection, other: &Collection, present: bool) -> Vec<JsValue> {
    from.keys().into_iter().filter(|value| other.has(value) == present).collect()
}

pub fn set_union(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, |a, b| { let mut all = a.keys(); all.extend(b.keys()); all })
}

pub fn set_intersection(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, |a, b| if a.len() <= b.len() { select(&a, &b, true) } else { select(&b, &a, true) })
}

pub fn set_difference(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, |a, b| select(&a, &b, false))
}

pub fn set_symmetric_difference(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, |a, b| { let mut all = select(&a, &b, false); all.extend(select(&b, &a, false)); all })
}

pub fn set_is_subset_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    relate(vm, args, |a, b| select(a, b, false).is_empty())
}

pub fn set_is_superset_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    relate(vm, args, |a, b| select(b, a, false).is_empty())
}

pub fn set_is_disjoint_from(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    relate(vm, args, |a, b| select(a, b, true).is_empty())
}
