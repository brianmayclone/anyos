// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! WeakMap, WeakSet, WeakRef implementations.
//!
//! In our `no_std` environment without GC, these are simplified:
//! - WeakMap/WeakSet track weak keys. Cyclic values that retain their own
//!   keys require a tracing collector and are not reclaimed automatically.
//! - WeakRef.deref() always returns the held value (never collected).
//! - FinalizationRegistry tracks register/unregister entries but never
//!   invokes its cleanup callback (no GC hook).

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::{native_fn, Vm};
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// WeakMap
// ═══════════════════════════════════════════════════════════

pub const WEAKMAP_TAG: &str = "__weakmap__";

/// `new WeakMap()`
pub fn ctor_weakmap(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    construct(vm, WEAKMAP_TAG, args)
}

/// Tag the instance `new` has made and add the initial entries.
fn construct(vm: &mut Vm, tag: &str, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if let JsValue::Object(object) = &this {
        object.borrow_mut().internal_tag = Some(String::from(tag));
    }
    let Some(entries) = args.first().filter(|value| !value.is_nullish()) else { return JsValue::Undefined };
    for entry in super::native_map::collect_iterable_entries(vm, entries) {
        let (key, value) = if tag == WEAKSET_TAG {
            (entry, JsValue::Bool(true))
        } else {
            (vm.get_property_invoking_getter(&entry, "0"), vm.get_property_invoking_getter(&entry, "1"))
        };
        if vm.pending_exception.is_some() {
            break;
        }
        if !insert(&this, Some(&key), value) {
            vm.throw_native(vm.make_type_error("Invalid value used as weak key"));
            break;
        }
    }
    JsValue::Undefined
}

fn obj_ptr(val: &JsValue) -> Option<usize> {
    match val {
        JsValue::Object(rc) => Some(Rc::as_ptr(rc) as usize),
        JsValue::Array(rc) => Some(Rc::as_ptr(rc) as usize),
        JsValue::Function(rc) => Some(Rc::as_ptr(rc) as usize),
        _ => None,
    }
}

/// Retain the Rc allocation, never the key itself. Its address cannot be
/// recycled for another JS object until we remove the matching weak handle.
#[derive(Clone, Debug, Default)]
pub(crate) struct WeakEntries {
    entries: BTreeMap<usize, (alloc::rc::Weak<dyn core::any::Any>, JsValue)>,
    /// Symbols live as long as the engine.
    symbols: BTreeMap<crate::text::JsStr, JsValue>,
    sweep_at: usize,
}

/// False if the key can not be held weakly.
fn insert(this: &JsValue, key: Option<&JsValue>, value: JsValue) -> bool {
    let (JsValue::Object(object), Some(key)) = (this, key) else { return false };
    let weak: alloc::rc::Weak<dyn core::any::Any> = match key {
        JsValue::Object(rc) => Rc::<RefCell<_>>::downgrade(rc),
        JsValue::Array(rc) => Rc::<RefCell<_>>::downgrade(rc),
        JsValue::Function(rc) => Rc::<RefCell<_>>::downgrade(rc),
        JsValue::String(symbol) if super::is_symbol_value(key) => {
            let mut object = object.borrow_mut();
            object.weak_entries.get_or_insert_with(Default::default).symbols.insert(symbol.clone(), value);
            return true;
        }
        _ => return false,
    };
    let mut object = object.borrow_mut();
    let table = object.weak_entries.get_or_insert_with(Default::default);
    // Amortize pruning for large live collections while bounding stale
    // allocations when keys are mostly temporary.
    if table.entries.len() >= table.sweep_at {
        table.entries.retain(|_, (key, _)| key.strong_count() != 0);
        table.sweep_at = table.entries.len().saturating_mul(2).max(64);
    }
    table.entries.insert(weak.as_ptr() as *const () as usize, (weak, value));
    true
}

fn lookup(vm: &Vm, args: &[JsValue]) -> Option<JsValue> {
    let JsValue::Object(object) = &vm.current_this else { return None };
    let object = object.borrow();
    if let JsValue::String(symbol) = args.first()? {
        return object.weak_entries.as_ref()?.symbols.get(symbol).cloned();
    }
    let id = obj_ptr(args.first()?)?;
    let (_, value) = object.weak_entries.as_ref()?.entries.get(&id)?;
    Some(value.clone())
}

/// `WeakMap.prototype.set(key, value)`
pub fn weakmap_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !insert(&vm.current_this, args.first(), args.get(1).cloned().unwrap_or(JsValue::Undefined)) {
        vm.throw_native(vm.make_type_error("Invalid value used as weak map key"));
    }
    vm.current_this.clone()
}

pub fn weakmap_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    lookup(vm, args).unwrap_or(JsValue::Undefined)
}

pub fn weakmap_has(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(lookup(vm, args).is_some())
}

pub fn weakmap_delete(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let JsValue::Object(object) = &vm.current_this else { return JsValue::Bool(false) };
    if let Some(JsValue::String(symbol)) = args.first() {
        return JsValue::Bool(object.borrow_mut().weak_entries.as_mut().and_then(|table| table.symbols.remove(symbol)).is_some());
    }
    let Some(id) = args.first().and_then(obj_ptr) else { return JsValue::Bool(false) };
    JsValue::Bool(object.borrow_mut().weak_entries.as_mut()
        .and_then(|table| table.entries.remove(&id)).is_some())
}

// ═══════════════════════════════════════════════════════════
// WeakSet
// ═══════════════════════════════════════════════════════════

pub const WEAKSET_TAG: &str = "__weakset__";

/// `new WeakSet()`
pub fn ctor_weakset(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    construct(vm, WEAKSET_TAG, args)
}

/// `WeakSet.prototype.add(value)`
pub fn weakset_add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !insert(&vm.current_this, args.first(), JsValue::Bool(true)) {
        vm.throw_native(vm.make_type_error("Invalid value used in weak set"));
    }
    vm.current_this.clone()
}

pub fn weakset_has(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    weakmap_has(vm, args)
}

pub fn weakset_delete(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    weakmap_delete(vm, args)
}

#[cfg(test)]
mod tests {
    use crate::JsEngine;

    #[test]
    fn weak_keys_survive_address_reuse_and_stay_private() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const map = new WeakMap(), set = new WeakSet();
            const keep = [{}, [], function() {}];
            let ok = true;
            for (const k of keep) {
                map.set(k, undefined);
                set.add(k);
            }
            for (let i=0; i<5000; ++i) {
                let key = {};
                if (map.has(key) || set.has(key)) ok = false;
                map.set(key, i);
                set.add(key);
                if (map.get(key) !== i || !set.has(key)) ok = false;
            }
            for (const k of keep) {
                if (!map.has(k) || !set.has(k) || !map.delete(k) || !set.delete(k)
                    || map.delete(k) || set.delete(k)) ok = false;
            }
            ok && !Object.keys(map).length && !Object.keys(set).length
        "#);
        assert!(value.to_boolean());
    }
}

// ═══════════════════════════════════════════════════════════
// WeakRef
// ═══════════════════════════════════════════════════════════

pub const WEAKREF_TAG: &str = "__weakref__";

/// `new WeakRef(target)`
pub fn ctor_weakref(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    if let JsValue::Object(obj) = &vm.current_this {
        let mut o = obj.borrow_mut();
        o.internal_tag = Some(String::from(WEAKREF_TAG));
        o.set_hidden(String::from("__target"), target);
    }
    JsValue::Undefined
}

/// `WeakRef.prototype.deref()`
pub fn weakref_deref(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if let JsValue::Object(obj) = &this {
        let o = obj.borrow();
        let target = o.get("__target");
        if target.is_undefined() || target.is_null() {
            JsValue::Undefined
        } else {
            target
        }
    } else {
        JsValue::Undefined
    }
}

// ═══════════════════════════════════════════════════════════
// FinalizationRegistry
// ═══════════════════════════════════════════════════════════
//
// Without GC integration the cleanup callback can never be invoked, but
// register/unregister still maintain the registered cell list so that
// programs which round-trip values through the registry observe consistent
// behaviour. Each registry stores a `__entries` array of `[target, held,
// token]` triples on a hidden slot.

/// `new FinalizationRegistry(callback)`
///
/// ES2023 §26.2.1.1: throws TypeError if `callback` is not callable.
pub fn ctor_finalization_registry(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !callback.is_function() {
        let err = vm.make_type_error("FinalizationRegistry callback must be callable");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let mut obj = JsObject::new();
    obj.prototype = Some(vm.object_proto.clone());
    obj.internal_tag = Some(String::from("__finalization_registry__"));
    obj.set_hidden(String::from("__callback"), callback);
    obj.set_hidden(
        String::from("__entries"),
        JsValue::Array(Rc::new(RefCell::new(JsArray::new()))),
    );
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

fn fr_entries(this: &JsValue) -> Option<Rc<RefCell<JsArray>>> {
    if let JsValue::Object(obj) = this {
        if let JsValue::Array(arr) = obj.borrow().get("__entries") {
            return Some(arr);
        }
    }
    None
}

/// `FinalizationRegistry.prototype.register(target, heldValue [, unregisterToken])`
///
/// ES2023 §26.2.3.2. Stores the entry; the cleanup callback is never invoked
/// in this implementation because there is no GC hook, but `unregister` can
/// still locate and remove the entry by token.
pub fn fr_register(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !matches!(
        target,
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
    ) {
        let err = vm.make_type_error("FinalizationRegistry.register target must be an object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let held = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let token = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    if let Some(entries) = fr_entries(&this) {
        let entry = JsArray::new();
        let entry_rc = Rc::new(RefCell::new(entry));
        {
            let mut e = entry_rc.borrow_mut();
            e.push(target);
            e.push(held);
            e.push(token);
        }
        entries.borrow_mut().push(JsValue::Array(entry_rc));
    }
    JsValue::Undefined
}

/// `FinalizationRegistry.prototype.unregister(token)`
///
/// ES2023 §26.2.3.3. Removes every entry with a matching unregister token
/// using SameValue comparison. Returns `true` if at least one entry was
/// removed.
pub fn fr_unregister(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let token = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !matches!(
        token,
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
    ) {
        let err = vm.make_type_error("FinalizationRegistry.unregister token must be an object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let Some(entries) = fr_entries(&this) else {
        return JsValue::Bool(false);
    };
    let mut removed = false;
    let mut arr = entries.borrow_mut();
    let mut keep: alloc::vec::Vec<JsValue> = alloc::vec::Vec::new();
    let len = arr.length;
    for i in 0..len {
        let entry = arr.get(i);
        let entry_token = if let JsValue::Array(inner) = &entry {
            inner.borrow().get(2)
        } else {
            JsValue::Undefined
        };
        if same_value_object(&entry_token, &token) {
            removed = true;
        } else {
            keep.push(entry);
        }
    }
    arr.elements.clear();
    arr.length = 0;
    for v in keep {
        arr.push(v);
    }
    JsValue::Bool(removed)
}

/// SameValue comparison restricted to object identity (Rc pointer equality).
/// Sufficient for unregister tokens, which must be objects.
fn same_value_object(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Object(x), JsValue::Object(y)) => Rc::ptr_eq(x, y),
        (JsValue::Array(x), JsValue::Array(y)) => Rc::ptr_eq(x, y),
        (JsValue::Function(x), JsValue::Function(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}
