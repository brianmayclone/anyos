// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! ES2022-2024 additions to built-in prototypes.
//!
//! - Array: findLast, findLastIndex, toReversed, toSorted, toSpliced, with, at (already done)
//! - Object: hasOwn, groupBy
//! - String: isWellFormed, toWellFormed
//! - Error: cause support
//! - structuredClone

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::Vm;
use crate::collection::Slot;
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Array.prototype additions (ES2023+)
// ═══════════════════════════════════════════════════════════

/// Length of an array-like `this` per ES `LengthOfArrayLike`. Reads the
/// `length` property (invoking accessors), coerces it via ToInteger, and
/// propagates any exceptions through `pending_exception`.
fn array_like_length(vm: &mut Vm, this: &JsValue) -> Option<usize> {
    let len_val = vm.get_property_invoking_getter(this, "length");
    if vm.pending_exception.is_some() {
        return None;
    }
    let n = super::native_array::to_number_vm(vm, &len_val);
    if vm.pending_exception.is_some() {
        return None;
    }
    if n.is_nan() || n <= 0.0 {
        Some(0)
    } else if !n.is_finite() {
        Some(usize::MAX)
    } else {
        Some(n as usize)
    }
}

/// Generic Get(O, k) for findLast/findLastIndex paths. Falls back to
/// direct array indexing for `JsValue::Array`, otherwise invokes any
/// accessor on the object.
fn array_like_get(vm: &mut Vm, this: &JsValue, idx: usize) -> Option<JsValue> {
    let key = alloc::format!("{}", idx);
    let val = match this {
        JsValue::Array(arr) => {
            let a = arr.borrow();
            if let Some(v) = a.elements.get(&idx) {
                v.clone()
            } else {
                drop(a);
                vm.get_property_invoking_getter(this, &key)
            }
        }
        _ => vm.get_property_invoking_getter(this, &key),
    };
    if vm.pending_exception.is_some() {
        return None;
    }
    Some(val)
}

/// `Array.prototype.findLast(callback)`
pub fn array_find_last(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    // §1: Let O be ? ToObject(this value). For null/undefined this fails.
    if matches!(this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Array.prototype.findLast called on null or undefined");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let len = match array_like_length(vm, &this) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if len == 0 {
        return JsValue::Undefined;
    }
    let mut k = len;
    while k > 0 {
        k -= 1;
        let el = match array_like_get(vm, &this, k) {
            Some(v) => v,
            None => return JsValue::Undefined,
        };
        let val = vm.call_value(
            &callback,
            &[el.clone(), JsValue::Number(k as f64), this.clone()],
            JsValue::Undefined,
        );
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return JsValue::Undefined;
        }
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if val.to_boolean() {
            return el;
        }
    }
    JsValue::Undefined
}

/// `Array.prototype.findLastIndex(callback)`
pub fn array_find_last_index(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if matches!(this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Array.prototype.findLastIndex called on null or undefined");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let len = match array_like_length(vm, &this) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if len == 0 {
        return JsValue::Number(-1.0);
    }
    let mut k = len;
    while k > 0 {
        k -= 1;
        let el = match array_like_get(vm, &this, k) {
            Some(v) => v,
            None => return JsValue::Undefined,
        };
        let val = vm.call_value(
            &callback,
            &[el, JsValue::Number(k as f64), this.clone()],
            JsValue::Undefined,
        );
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return JsValue::Undefined;
        }
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if val.to_boolean() {
            return JsValue::Number(k as f64);
        }
    }
    JsValue::Number(-1.0)
}

/// `Array.prototype.toReversed()` — non-mutating reverse
pub fn array_to_reversed(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if let JsValue::Array(arr) = &this {
        let mut dense = arr.borrow().to_dense_vec();
        dense.reverse();
        JsValue::new_array(dense)
    } else {
        JsValue::new_array(Vec::new())
    }
}

/// `Array.prototype.toSorted(compareFn?)` — non-mutating sort. Per
/// ES §23.1.3.34: read all elements first, then sort using SortCompare.
/// Exceptions from accessor reads or from the user-supplied comparator
/// must abort the sort and propagate.
pub fn array_to_sorted(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if matches!(this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Array.prototype.toSorted called on null or undefined");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let compare_fn = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !compare_fn.is_undefined() && !compare_fn.is_function() {
        let err = vm.make_type_error("toSorted: compareFn must be a function or undefined");
        vm.throw_native(err);
        return JsValue::Undefined;
    }

    let len = match array_like_length(vm, &this) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    // Guard against pathological lengths from array-likes that report e.g.
    // 2^53 — we can't allocate that and tests using such lengths usually
    // expect a TypeError or different code path.
    if len > 16 * 1024 * 1024 {
        let err = vm.make_range_error("Invalid array length");
        vm.throw_native(err);
        return JsValue::Undefined;
    }

    // Step 5: read all len entries (this can throw via accessors).
    let mut items: Vec<JsValue> = Vec::with_capacity(len);
    for k in 0..len {
        let v = match array_like_get(vm, &this, k) {
            Some(v) => v,
            None => return JsValue::Undefined,
        };
        items.push(v);
    }

    // Step 6: SortIndexedProperties with the SortCompare abstract operation.
    // We use insertion sort so we can stop on the first abrupt completion
    // without invoking sort_by's panic-on-throw behaviour.
    let n = items.len();
    for i in 1..n {
        let mut j = i;
        while j > 0 {
            let cmp = sort_compare(vm, &compare_fn, &items[j - 1], &items[j]);
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if cmp <= 0 {
                break;
            }
            items.swap(j - 1, j);
            j -= 1;
        }
    }

    JsValue::new_array(items)
}

/// SortCompare(x, y) — returns negative, zero, or positive `i32`.
/// Mirrors ECMA §23.1.3.30.2 with `READ-THROUGH-HOLES` behaviour
/// (undefined is sorted to the end when no comparator is supplied).
fn sort_compare(vm: &mut Vm, compare_fn: &JsValue, x: &JsValue, y: &JsValue) -> i32 {
    let x_undef = matches!(x, JsValue::Undefined);
    let y_undef = matches!(y, JsValue::Undefined);
    if x_undef && y_undef {
        return 0;
    }
    if x_undef {
        return 1;
    }
    if y_undef {
        return -1;
    }
    if let JsValue::Function(_) = compare_fn {
        let result = vm.call_value(compare_fn, &[x.clone(), y.clone()], JsValue::Undefined);
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return 0;
        }
        if vm.pending_exception.is_some() {
            return 0;
        }
        let n = super::native_array::to_number_vm(vm, &result);
        if vm.pending_exception.is_some() {
            return 0;
        }
        if n.is_nan() {
            return 0;
        }
        if n < 0.0 {
            return -1;
        }
        if n > 0.0 {
            return 1;
        }
        return 0;
    }
    // No comparator: compare as strings.
    let sx = x.to_js_string();
    let sy = y.to_js_string();
    if sx < sy {
        -1
    } else if sx > sy {
        1
    } else {
        0
    }
}

/// `Array.prototype.toSpliced(start, deleteCount, ...items)` — non-mutating splice
pub fn array_to_spliced(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0, 1]) else { return JsValue::Undefined };
    let this = vm.current_this.clone();
    if let JsValue::Array(arr) = &this {
        let dense = arr.borrow().to_dense_vec();
        let len = dense.len();
        let start_raw = args.first().map(|v| v.to_number() as i64).unwrap_or(0);
        let start = if start_raw < 0 {
            (len as i64 + start_raw).max(0) as usize
        } else {
            (start_raw as usize).min(len)
        };
        let delete_count = args
            .get(1)
            .map(|v| (v.to_number() as usize).min(len - start))
            .unwrap_or(len - start);
        let items: Vec<JsValue> = args.iter().skip(2).cloned().collect();

        let mut result = Vec::with_capacity(len - delete_count + items.len());
        result.extend_from_slice(&dense[..start]);
        result.extend(items);
        if start + delete_count < len {
            result.extend_from_slice(&dense[start + delete_count..]);
        }
        JsValue::new_array(result)
    } else {
        JsValue::new_array(Vec::new())
    }
}

/// `Array.prototype.with(index, value)` — non-mutating index replacement
pub fn array_with(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0]) else { return JsValue::Undefined };
    let this = vm.current_this.clone();
    if let JsValue::Array(arr) = &this {
        let mut dense = arr.borrow().to_dense_vec();
        let len = dense.len();
        let idx_raw = args.first().map(|v| v.to_number() as i64).unwrap_or(0);
        let idx = if idx_raw < 0 {
            (len as i64 + idx_raw) as usize
        } else {
            idx_raw as usize
        };
        let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
        if idx >= len {
            vm.throw_native(vm.make_range_error("Invalid array index"));
            return JsValue::Undefined;
        }
        dense[idx] = value;
        JsValue::new_array(dense)
    } else {
        JsValue::new_array(Vec::new())
    }
}

// ═══════════════════════════════════════════════════════════
// Object additions (ES2022+)
// ═══════════════════════════════════════════════════════════

/// `Object.hasOwn(obj, prop)` — ES2022
pub fn object_has_own(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[1]) else { return JsValue::Undefined };
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let key = args.get(1).map(|v| v.to_js_string()).unwrap_or_default();
    match &target {
        JsValue::Object(obj) => JsValue::Bool(obj.borrow().has_own(&key)),
        _ => JsValue::Bool(false),
    }
}

/// `Object.groupBy(items, callback)` — ES2024
pub fn object_group_by(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let items = args.first().cloned().unwrap_or(JsValue::Undefined);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);

    let result = JsValue::new_object();
    if let JsValue::Object(result) = &result {
        result.borrow_mut().prototype = None;
    }
    let entries = super::native_map::collect_iterable_entries(vm, &items);
    {
        for (i, item) in entries.iter().enumerate() {
            let key = vm.call_value(&callback, &[item.clone(), JsValue::Number(i as f64)], JsValue::Undefined);
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            let key = key.to_js_string();
            let group = result.get_property(&key);
            if let JsValue::Array(grp) = &group {
                grp.borrow_mut().push(item.clone());
            } else {
                let new_arr = JsValue::new_array(alloc::vec![item.clone()]);
                result.set_property(key, new_arr);
            }
        }
    }
    result
}

// ═══════════════════════════════════════════════════════════
// String additions
// ═══════════════════════════════════════════════════════════

/// `String.prototype.isWellFormed()` — ES2024
pub fn string_is_well_formed(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    // 1. Let O be ? RequireObjectCoercible(this value).
    // 2. Let S be ? ToString(O).
    // ToString must invoke Symbol.toPrimitive / toString and propagate exceptions.
    let s = match super::native_string::this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    JsValue::Bool(crate::units::is_well_formed(&s))
}

/// `String.prototype.toWellFormed()` — ES2024
pub fn string_to_well_formed(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    // 1. Let O be ? RequireObjectCoercible(this value).
    // 2. Let S be ? ToString(O).
    let s = match super::native_string::this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    JsValue::String(crate::units::well_formed(&s).into_owned().into())
}

// ═══════════════════════════════════════════════════════════
// structuredClone
// ═══════════════════════════════════════════════════════════

/// `structuredClone(value)`. Shared and cyclic references stay shared.
pub fn structured_clone(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    match deep_clone(&value, &mut BTreeMap::new()) {
        Some(clone) => clone,
        None => {
            let error = vm.make_type_error("Value could not be cloned");
            error.set_property("name".into(), JsValue::String("DataCloneError".into()));
            error.set_property("code".into(), JsValue::Number(25.0));
            // In a page it is one of the exceptions of the DOM.
            let page = vm.get_global("DOMException");
            let page = vm.get_property_with_proto(&page, "prototype");
            if let (JsValue::Object(error), JsValue::Object(page)) = (&error, page) {
                error.borrow_mut().prototype = Some(page);
            }
            vm.throw_native(error);
            JsValue::Undefined
        }
    }
}

fn deep_clone(value: &JsValue, seen: &mut BTreeMap<usize, JsValue>) -> Option<JsValue> {
    match value {
        JsValue::Object(object) => {
            let id = Rc::as_ptr(object) as *const u8 as usize;
            if let Some(clone) = seen.get(&id) {
                return Some(clone.clone());
            }
            if object.borrow().internal_tag.as_deref() == Some("__blob__") {
                // The content of a blob never changes.
                return Some(value.clone());
            }
            let source = object.borrow();
            let clone = Rc::new(RefCell::new(JsObject::new()));
            seen.insert(id, JsValue::Object(clone.clone()));
            {
                let mut target = clone.borrow_mut();
                target.internal_tag = source.internal_tag.clone();
                target.prototype = source.prototype.clone();
                target.primitive_value = source.primitive_value.clone();
                target.view = source.view.clone();
                if let Some(bytes) = &source.buffer_data {
                    // Views and their buffer keep sharing one allocation.
                    let id = Rc::as_ptr(bytes) as *const u8 as usize;
                    let holder = seen.entry(id).or_insert_with(|| {
                        let mut holder = JsObject::new();
                        holder.buffer_data = Some(Rc::new(RefCell::new(bytes.borrow().clone())));
                        JsValue::Object(Rc::new(RefCell::new(holder)))
                    });
                    if let JsValue::Object(holder) = holder {
                        target.buffer_data = holder.borrow().buffer_data.clone();
                    }
                }
            }
            if let Some(slot @ (Slot::Map(storage) | Slot::Set(storage))) = &source.collection {
                let copy = crate::collection::Shared::default();
                clone.borrow_mut().collection = Some(match slot {
                    Slot::Map(_) => Slot::Map(copy.clone()),
                    _ => Slot::Set(copy.clone()),
                });
                for (key, value) in storage.borrow().entries() {
                    let (key, value) = (deep_clone(key, seen)?, deep_clone(value, seen)?);
                    copy.borrow_mut().set(key, value);
                }
            }
            let mut names: Vec<_> = source.properties.iter().collect();
            names.sort_by_key(|(_, property)| property.order);
            for (name, property) in names {
                // Internal slots are hidden data properties of plain natives.
                if !property.enumerable && !name.starts_with("__") && source.internal_tag.is_none() {
                    continue;
                }
                let mut copy = property.clone();
                copy.value = deep_clone(&property.value, seen)?;
                clone.borrow_mut().define_descriptor(name.clone().into(), copy);
            }
            Some(JsValue::Object(clone))
        }
        JsValue::Array(array) => {
            let id = Rc::as_ptr(array) as *const u8 as usize;
            if let Some(clone) = seen.get(&id) {
                return Some(clone.clone());
            }
            let source = array.borrow();
            let clone = Rc::new(RefCell::new(JsArray::new()));
            seen.insert(id, JsValue::Array(clone.clone()));
            for (&index, value) in source.elements.iter() {
                let value = deep_clone(value, seen)?;
                clone.borrow_mut().elements.insert(index, value);
            }
            clone.borrow_mut().length = source.length;
            Some(JsValue::Array(clone))
        }
        JsValue::Function(_) => None,
        value if super::is_symbol_value(value) => None,
        // Primitives are copied by value
        other => Some(other.clone()),
    }
}
