//! Array.prototype methods and Array static methods.

use super::iterators::Class;
use crate::collection::{IterKind, Source};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::cmp::Ordering;

use super::native_proxy;
use super::native_symbol;
use super::Vm;
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Helper: extract array elements from `this`
// ═══════════════════════════════════════════════════════════

fn this_array(vm: &Vm) -> Option<Rc<RefCell<JsArray>>> {
    match &vm.current_this {
        JsValue::Array(a) => Some(a.clone()),
        _ => None,
    }
}

/// Resolve a possibly-negative index against a length.
pub(super) fn resolve_index(idx: f64, len: usize) -> usize {
    let int = if idx.is_nan() {
        0.0
    } else if idx.is_infinite() {
        idx
    } else {
        (idx as i64) as f64
    };
    if int < 0.0 {
        let r = len as f64 + int;
        if r < 0.0 {
            0
        } else {
            r as usize
        }
    } else {
        (int as usize).min(len)
    }
}

const MAX_SAFE_INTEGER_LEN: usize = 9_007_199_254_740_991;
const SPARSE_INDEX_SCAN_THRESHOLD: usize = 4096;

/// ToNumber with VM — calls valueOf/toString on Objects per ES2023 §7.1.4.
/// Throws TypeError if ToPrimitive fails (both valueOf and toString return objects).
pub fn to_number_vm(vm: &mut Vm, val: &JsValue) -> f64 {
    match val {
        JsValue::Empty => f64::NAN,
        JsValue::Number(n) => *n,
        JsValue::String(s) => {
            if s.starts_with("__symbol_") {
                let err = vm.make_type_error("Cannot convert a Symbol value to a number");
                vm.throw_native(err);
                return f64::NAN;
            }
            crate::value::parse_js_float(s)
        }
        JsValue::Bool(true) => 1.0,
        JsValue::Bool(false) => 0.0,
        JsValue::Null => 0.0,
        JsValue::Undefined => f64::NAN,
        JsValue::Object(_) => {
            // §7.1.4 ToNumber for Object: ToPrimitive(value, hint number) and
            // recurse on the resulting primitive. Exceptions thrown by
            // valueOf/toString/Symbol.toPrimitive propagate via pending_exception.
            let prim = vm.to_primitive_for_op(val.clone(), "number");
            if vm.pending_exception.is_some() {
                return f64::NAN;
            }
            to_number_vm(vm, &prim)
        }
        JsValue::Array(_) | JsValue::Function(_) => {
            let prim = vm.to_primitive_for_op(val.clone(), "number");
            if vm.pending_exception.is_some() {
                return f64::NAN;
            }
            to_number_vm(vm, &prim)
        }
        JsValue::BigInt(bi) => bi.to_f64(),
    }
}

/// Convert a JsValue to a length (ToLength), using to_number_vm.
fn to_length_vm(vm: &mut Vm, val: &JsValue) -> usize {
    let n = to_number_vm(vm, val);
    if n.is_nan() || n < 0.0 {
        0
    } else if !n.is_finite() {
        MAX_SAFE_INTEGER_LEN
    } else {
        (n as u64).min(MAX_SAFE_INTEGER_LEN as u64) as usize
    }
}

fn coerce_array_like_this(vm: &mut Vm) -> Option<JsValue> {
    match &vm.current_this {
        JsValue::Null | JsValue::Undefined => {
            let err = vm.make_type_error("Cannot convert undefined or null to object");
            vm.throw_native(err);
            None
        }
        JsValue::Bool(_) | JsValue::Number(_) | JsValue::String(_) | JsValue::BigInt(_) => {
            Some(wrap_primitive_for_concat(vm, &vm.current_this.clone()))
        }
        _ => Some(vm.current_this.clone()),
    }
}

pub(super) fn array_like_length(vm: &mut Vm, this_obj: &JsValue) -> Option<usize> {
    // An array always owns its length as a data property.
    if let JsValue::Array(array) = this_obj {
        return Some(array.borrow().len());
    }
    let len_val = vm.get_property_invoking_getter(this_obj, "length");
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return None;
    }
    let n = to_length_vm(vm, &len_val);
    if vm.pending_exception.is_some() {
        return None;
    }
    Some(n)
}

fn array_like_has_index(vm: &mut Vm, this_obj: &JsValue, idx: usize) -> Option<bool> {
    if super::native_object::foreign_prototype(vm, this_obj).is_some() {
        return vm.has_property(this_obj, &alloc::format!("{idx}"));
    }
    has_concat_property(vm, this_obj, &alloc::format!("{}", idx))
}

/// The element at `idx`, or `None` for a hole or a pending exception.
fn present_element(vm: &mut Vm, this_obj: &JsValue, idx: usize) -> Option<JsValue> {
    // Indexed descriptors are kept among the named properties.
    if let JsValue::Array(array) = this_obj {
        let array = array.borrow();
        if array.properties.is_empty() && array.has(idx) {
            return Some(array.get(idx));
        }
    }
    if !array_like_has_index(vm, this_obj, idx).unwrap_or(false) {
        return None;
    }
    let element = vm.get_property_invoking_getter(this_obj, &alloc::format!("{}", idx));
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    vm.pending_exception.is_none().then_some(element)
}

pub(crate) fn array_effective_proto_value(vm: &Vm, arr: &JsArray) -> JsValue {
    match arr.properties.get("__proto__") {
        Some(prop) => prop.value.clone(),
        None => JsValue::Object(arr.prototype.as_ref().unwrap_or(&vm.array_proto).clone()),
    }
}

/// Coerce `this` to an object and read its `length` once.
fn this_array_like_len(vm: &mut Vm) -> Option<(JsValue, usize)> {
    let this_obj = coerce_array_like_this(vm)?;
    let len = array_like_length(vm, &this_obj)?;
    Some((this_obj, len))
}

/// Snapshot present array-like entries from `this`.
fn this_array_like_entries(vm: &mut Vm) -> Option<(JsValue, usize, Vec<(usize, JsValue)>)> {
    let (this_obj, len) = this_array_like_len(vm)?;
    if let Some(array) = dense_array(vm, &this_obj) {
        let entries = array.borrow().iter_entries().map(|(at, value)| (at, value.clone())).collect();
        return Some((this_obj, len, entries));
    }
    let mut entries = Vec::new();
    if len > SPARSE_INDEX_SCAN_THRESHOLD {
        let mut indices = Vec::new();
        collect_numeric_keys_from_value(vm, &this_obj, len, &mut indices);
        indices.sort_unstable();
        indices.dedup();
        for idx in indices {
            let val = vm.get_property_invoking_getter(&this_obj, &alloc::format!("{}", idx));
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
            }
            if vm.pending_exception.is_some() {
                return None;
            }
            entries.push((idx, val));
        }
        return Some((this_obj, len, entries));
    }
    for idx in 0..len {
        if !array_like_has_index(vm, &this_obj, idx)? {
            continue;
        }
        let val = vm.get_property_invoking_getter(&this_obj, &alloc::format!("{}", idx));
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
        }
        if vm.pending_exception.is_some() {
            return None;
        }
        entries.push((idx, val));
    }
    Some((this_obj, len, entries))
}

/// Validate that a callback is callable. Returns false and throws TypeError if not.
fn require_callable(vm: &mut Vm, callback: &JsValue) -> bool {
    if callback.is_function() {
        true
    } else {
        let msg = alloc::format!("{} is not a function", callback.to_js_string());
        let err = vm.make_type_error(&msg);
        vm.throw_native(err);
        false
    }
}

/// Check if `this` is null/undefined and throw TypeError if so.
/// Returns true if the check passed (this is valid), false if TypeError was thrown.
fn require_object_coercible(vm: &mut Vm) -> bool {
    if matches!(&vm.current_this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        false
    } else {
        true
    }
}

fn is_string_receiver(value: &JsValue) -> bool {
    match value {
        JsValue::String(_) => true,
        JsValue::Object(obj) => matches!(
            obj.borrow().primitive_value.as_deref(),
            Some(JsValue::String(_))
        ),
        _ => false,
    }
}

fn array_like_max_length_for(value: &JsValue) -> usize {
    if matches!(value, JsValue::Array(_)) {
        0xFFFF_FFFF
    } else {
        MAX_SAFE_INTEGER_LEN
    }
}

fn set_array_like_length_or_throw(vm: &mut Vm, this_obj: &JsValue, new_len: usize) -> bool {
    if !vm.set_property_or_throw(this_obj, "length", JsValue::Number(new_len as f64)) {
        return false;
    }
    match this_obj {
        JsValue::Array(arr) => {
            arr.borrow_mut().length = new_len;
        }
        JsValue::Object(obj) => {
            let mut o = obj.borrow_mut();
            if let Some(prop) = o.properties.get_mut("length") {
                prop.value = JsValue::Number(new_len as f64);
            }
        }
        _ => {}
    }
    true
}

// ═══════════════════════════════════════════════════════════
// Mutating methods
// ═══════════════════════════════════════════════════════════

pub fn array_push(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let Some(this_obj) = coerce_array_like_this(vm) else {
        return JsValue::Undefined;
    };
    let Some(current_len) = array_like_length(vm, &this_obj) else {
        return JsValue::Undefined;
    };
    // A plain array cannot intercept these writes. Preserve the general
    // algorithm for modified prototypes, descriptors and length overflow
    // (an overflowing push can leave observable partial writes).
    if let JsValue::Array(arr) = &this_obj {
        let mut arr = arr.borrow_mut();
        if vm.plain_array(&arr)
            && current_len == arr.len()
            && current_len.checked_add(args.len()).is_some_and(|n| n <= u32::MAX as usize)
        {
            for value in args {
                arr.push(value.clone());
            }
            return JsValue::Number(arr.len() as f64);
        }
    }
    if !matches!(this_obj, JsValue::Array(_)) {
        let max_len = array_like_max_length_for(&this_obj);
        if current_len > max_len.saturating_sub(args.len()) {
            let err = vm.make_type_error("Invalid array length");
            vm.throw_native(err);
            return JsValue::Undefined;
        }
    }
    let mut new_len = current_len;
    for arg in args {
        if !vm.set_property_or_throw(&this_obj, &alloc::format!("{}", new_len), arg.clone()) {
            return JsValue::Undefined;
        }
        new_len += 1;
    }
    if matches!(this_obj, JsValue::Array(_)) && new_len > 0xFFFF_FFFF {
        let err = vm.make_range_error("Invalid array length");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    if !set_array_like_length_or_throw(vm, &this_obj, new_len) {
        return JsValue::Undefined;
    }
    JsValue::Number(new_len as f64)
}

pub fn array_pop(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let Some(this_obj) = coerce_array_like_this(vm) else {
        return JsValue::Undefined;
    };
    let Some(len) = array_like_length(vm, &this_obj) else {
        return JsValue::Undefined;
    };
    if len == 0 {
        if !set_array_like_length_or_throw(vm, &this_obj, 0) {
            return JsValue::Undefined;
        }
        return JsValue::Undefined;
    }
    if let Some(array) = dense_array(vm, &this_obj) {
        if let Some(last) = array.borrow_mut().pop_dense() {
            return last;
        }
    }
    let index = len - 1;
    let elem = vm.get_property_invoking_getter(&this_obj, &alloc::format!("{}", index));
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if !vm.delete_property_or_throw(&this_obj, &alloc::format!("{}", index)) {
        return JsValue::Undefined;
    }
    if !set_array_like_length_or_throw(vm, &this_obj, index) {
        return JsValue::Undefined;
    }
    elem
}

/// An array without holes, descriptors or anything that watches its slots.
pub(super) fn dense_array(vm: &Vm, value: &JsValue) -> Option<Rc<RefCell<JsArray>>> {
    let JsValue::Array(array) = value else { return None };
    let plain = {
        let array = array.borrow();
        vm.plain_array(&array) && array.elements.len() == array.length
    };
    plain.then(|| array.clone())
}

/// The values of any other receiver, e.g. a proxy or an array-like object.
/// Holes stay out; `len` is the length they were read with.
fn read_all(vm: &mut Vm, this: &JsValue, len: usize) -> Option<Vec<(usize, JsValue)>> {
    let mut values = Vec::new();
    for index in 0..len {
        if let Some(value) = present_element(vm, this, index) {
            values.push((index, value));
        } else if vm.pending_exception.is_some() {
            return None;
        }
    }
    Some(values)
}

/// Store `values` one after the other through the receiver's own setters.
fn write_from(vm: &mut Vm, this: &JsValue, start: usize, values: &[JsValue]) -> bool {
    values.iter().enumerate()
        .all(|(i, value)| vm.set_property_or_throw(this, &alloc::format!("{}", start + i), value.clone()))
}

fn generic_splice(vm: &mut Vm, args: &[JsValue]) -> Option<JsValue> {
    let this = coerce_array_like_this(vm)?;
    let len = array_like_length(vm, &this)?;
    let start = resolve_index(args.first().map_or(0., |v| to_number_vm(vm, v)), len);
    let count = match args.get(1) {
        Some(count) => (to_number_vm(vm, count) as usize).min(len - start),
        None if args.is_empty() => 0,
        None => len - start,
    };
    if vm.pending_exception.is_some() {
        return None;
    }
    if len - count + args.len().saturating_sub(2) > MAX_LENGTH {
        let error = vm.make_type_error("The list would become too long");
        vm.throw_native(error);
        return None;
    }
    let removed = array_species_create(vm, &this, count)?;
    for index in 0..count {
        if let Some(value) = present_element(vm, &this, start + index) {
            if !concat_define_result_index(vm, &removed, index, value) {
                return None;
            }
        }
        if vm.pending_exception.is_some() {
            return None;
        }
    }
    let added = args.get(2..).unwrap_or(&[]);
    let new_len = len - count + added.len();
    if added.len() != count {
        for step in 0..len - start - count {
            let from = if added.len() < count { start + count + step } else { len - 1 - step };
            let to = alloc::format!("{}", from - count + added.len());
            let done = match present_element(vm, &this, from) {
                Some(value) => vm.set_property_or_throw(&this, &to, value),
                None if vm.pending_exception.is_some() => false,
                None => vm.delete_property_or_throw(&this, &to),
            };
            if !done {
                return None;
            }
        }
        for index in (new_len..len).rev() {
            if !vm.delete_property_or_throw(&this, &alloc::format!("{index}")) {
                return None;
            }
        }
    }
    (write_from(vm, &this, start, added) && set_array_like_length_or_throw(vm, &this, new_len)).then_some(removed)
}

/// `reverse` of a receiver that is not an array itself.
fn generic_reverse(vm: &mut Vm) -> Option<JsValue> {
    let this = coerce_array_like_this(vm)?;
    let len = array_like_length(vm, &this)?;
    for low in 0..len / 2 {
        let high = len - 1 - low;
        let first = present_element(vm, &this, low);
        if vm.pending_exception.is_some() {
            return None;
        }
        let last = present_element(vm, &this, high);
        if vm.pending_exception.is_some() {
            return None;
        }
        let none = first.is_none() && last.is_none();
        for (index, value) in [(low, last), (high, first)] {
            let index = alloc::format!("{index}");
            let done = none || match value {
                Some(value) => vm.set_property_or_throw(&this, &index, value),
                None => vm.delete_property_or_throw(&this, &index),
            };
            if !done {
                return None;
            }
        }
    }
    Some(this)
}

/// `sort` of a receiver that is not an array itself.
fn generic_reorder(vm: &mut Vm, reorder: impl FnOnce(&mut Vm, &mut Vec<JsValue>)) -> Option<JsValue> {
    let this = coerce_array_like_this(vm)?;
    let len = array_like_length(vm, &this)?;
    let mut values: Vec<JsValue> = read_all(vm, &this, len)?.into_iter().map(|(_, value)| value).collect();
    reorder(vm, &mut values);
    if vm.pending_exception.is_some() || !write_from(vm, &this, 0, &values) {
        return None;
    }
    // Holes gather behind the values.
    for index in values.len()..len {
        if !vm.delete_property_or_throw(&this, &alloc::format!("{index}")) {
            return None;
        }
    }
    Some(this)
}

pub fn array_shift(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let Some(this_obj) = coerce_array_like_this(vm) else {
        return JsValue::Undefined;
    };
    let Some(len) = array_like_length(vm, &this_obj) else {
        return JsValue::Undefined;
    };
    if len == 0 {
        if !set_array_like_length_or_throw(vm, &this_obj, 0) {
            return JsValue::Undefined;
        }
        return JsValue::Undefined;
    }
    if let Some(array) = dense_array(vm, &this_obj) {
        if let Some(first) = array.borrow_mut().shift_dense() {
            return first;
        }
    }
    let first = vm.get_property_invoking_getter(&this_obj, "0");
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    for k in 1..len {
        let from_key = alloc::format!("{}", k);
        let to_key = alloc::format!("{}", k - 1);
        let from_present = match array_like_has_index(vm, &this_obj, k) {
            Some(v) => v,
            None => return JsValue::Undefined,
        };
        if from_present {
            let from_val = vm.get_property_invoking_getter(&this_obj, &from_key);
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
            }
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if !vm.set_property_or_throw(&this_obj, &to_key, from_val) {
                return JsValue::Undefined;
            }
        } else if !vm.delete_property_or_throw(&this_obj, &to_key) {
            return JsValue::Undefined;
        }
    }
    if !vm.delete_property_or_throw(&this_obj, &alloc::format!("{}", len - 1)) {
        return JsValue::Undefined;
    }
    if !set_array_like_length_or_throw(vm, &this_obj, len - 1) {
        return JsValue::Undefined;
    }
    first
}

pub fn array_unshift(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let Some(this_obj) = coerce_array_like_this(vm) else {
        return JsValue::Undefined;
    };
    let Some(len) = array_like_length(vm, &this_obj) else {
        return JsValue::Undefined;
    };
    let max_len = array_like_max_length_for(&this_obj);
    if len > max_len.saturating_sub(args.len()) {
        let err = if matches!(this_obj, JsValue::Array(_)) {
            vm.make_range_error("Invalid array length")
        } else {
            vm.make_type_error("Invalid array length")
        };
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let arg_count = args.len();
    if let Some(array) = dense_array(vm, &this_obj) {
        let mut array = array.borrow_mut();
        let old = core::mem::take(&mut array.elements);
        array.replace_all(args.iter().cloned().chain(old.into_values()).collect());
        return JsValue::Number((len + arg_count) as f64);
    }
    if arg_count > 0 {
        for k in (0..len).rev() {
            let from_key = alloc::format!("{}", k);
            let to_key = alloc::format!("{}", k + arg_count);
            let from_present = match array_like_has_index(vm, &this_obj, k) {
                Some(v) => v,
                None => return JsValue::Undefined,
            };
            if from_present {
                let from_val = vm.get_property_invoking_getter(&this_obj, &from_key);
                if let Some(exc) = vm.last_exception.take() {
                    vm.pending_exception = Some(exc);
                }
                if vm.pending_exception.is_some() {
                    return JsValue::Undefined;
                }
                if !vm.set_property_or_throw(&this_obj, &to_key, from_val) {
                    return JsValue::Undefined;
                }
            } else if !vm.delete_property_or_throw(&this_obj, &to_key) {
                return JsValue::Undefined;
            }
        }
        for (j, item) in args.iter().enumerate() {
            if !vm.set_property_or_throw(&this_obj, &alloc::format!("{}", j), item.clone()) {
                return JsValue::Undefined;
            }
        }
    }
    let new_len = len + arg_count;
    if !set_array_like_length_or_throw(vm, &this_obj, new_len) {
        return JsValue::Undefined;
    }
    JsValue::Number(new_len as f64)
}

pub fn array_splice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    if let Some(arr) = this_array(vm) {
        // ES §22.1.3.29 step 4–7: compute start, then deleteCount with proper
        // ToInteger semantics. We then call ArraySpeciesCreate, which may
        // dispatch user-defined constructor / @@species accessors that throw.
        let len = arr.borrow().length;
        let start_raw = match args.first() {
            Some(v) => to_number_vm(vm, v),
            None => 0.0,
        };
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let start = resolve_index(start_raw, len);
        let delete_count = if args.len() > 1 {
            let dc = to_number_vm(vm, &args[1]);
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            (dc as usize).min(len.saturating_sub(start))
        } else {
            len.saturating_sub(start)
        };

        let this_value = JsValue::Array(arr.clone());
        let species = match array_species_create(vm, &this_value, delete_count) {
            Some(v) => v,
            None => return JsValue::Undefined,
        };

        let mut a = arr.borrow_mut();
        // Collect removed elements.
        let mut removed = Vec::new();
        for i in start..start + delete_count {
            removed.push(a.elements.remove(&i).unwrap_or(JsValue::Undefined));
        }

        let insert_items = if args.len() > 2 { &args[2..] } else { &[] };
        let diff = insert_items.len() as isize - delete_count as isize;

        if diff != 0 {
            // Shift elements after the deleted range.
            let after_start = start + delete_count;
            let entries_after: Vec<(usize, JsValue)> = a
                .elements
                .range(after_start..)
                .map(|(&k, v)| (k, v.clone()))
                .collect();
            for (k, _) in &entries_after {
                a.elements.remove(k);
            }
            for (k, v) in entries_after {
                let new_k = (k as isize + diff) as usize;
                a.elements.insert(new_k, v);
            }
            a.length = (len as isize + diff) as usize;
        }

        // Insert new elements.
        for (i, item) in insert_items.iter().enumerate() {
            a.elements.insert(start + i, item.clone());
        }

        drop(a);
        if let JsValue::Array(species) = &species {
            let mut species = species.borrow_mut();
            let proto = species.prototype.take();
            *species = JsArray::from_vec(removed);
            species.prototype = proto;
        } else {
            for (index, value) in removed.into_iter().enumerate() {
                if !concat_define_result_index(vm, &species, index, value) {
                    return JsValue::Undefined;
                }
            }
        }
        species
    } else {
        generic_splice(vm, args).unwrap_or(JsValue::Undefined)
    }
}

pub fn array_reverse(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    if let Some(arr) = this_array(vm) {
        arr.borrow_mut().reverse();
        JsValue::Array(arr)
    } else {
        generic_reverse(vm).unwrap_or(JsValue::Undefined)
    }
}

/// The order without a comparing function. `undefined` comes last.
fn sort_by_text(values: &mut [JsValue]) {
    values.sort_by_cached_key(|value| (value.is_undefined(), value.to_js_string()));
}

pub fn array_sort(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let comparefn = args.first().filter(|compare| !compare.is_undefined()).cloned();
    if comparefn.as_ref().is_some_and(|compare| !compare.is_function()) {
        vm.throw_native(vm.make_type_error("The comparison function must be either a function or undefined"));
        return JsValue::Undefined;
    }
    if let Some(arr) = this_array(vm) {
        let mut values: Vec<JsValue> = {
            let a = arr.borrow();
            a.elements.values().cloned().collect()
        };

        if let Some(cmp) = &comparefn {
            if cmp.is_function() {
                let cmp = cmp.clone();
                sort_values_with_compare(vm, &mut values, &cmp);
            }
        } else {
            sort_by_text(&mut values);
        }

        // Holes gather behind the values.
        let mut array = arr.borrow_mut();
        array.elements.clear();
        for (index, value) in values.into_iter().enumerate() {
            array.elements.insert(index, value);
        }
        drop(array);
        JsValue::Array(arr)
    } else {
        generic_reorder(vm, |vm, values| match &comparefn {
            Some(compare) => sort_values_with_compare(vm, values, compare),
            _ => sort_by_text(values),
        }).unwrap_or(JsValue::Undefined)
    }
}

pub(super) fn sort_values_with_compare(vm: &mut Vm, values: &mut Vec<JsValue>, cmp: &JsValue) {
    // `undefined` comes last, without asking the function.
    let all = values.len();
    values.retain(|value| !value.is_undefined());
    let len = values.len();
    if len > 1 {
        let mut scratch = values.clone();
        merge_sort_values(vm, values, &mut scratch, 0, len, cmp);
    }
    values.resize(all, JsValue::Undefined);
}

fn merge_sort_values(
    vm: &mut Vm,
    values: &mut [JsValue],
    scratch: &mut [JsValue],
    lo: usize,
    hi: usize,
    cmp: &JsValue,
) {
    let len = hi - lo;
    if len <= 16 {
        for i in (lo + 1)..hi {
            let item = values[i].clone();
            let mut j = i;
            while j > lo && compare_sort_values(vm, cmp, &values[j - 1], &item) == Ordering::Greater
            {
                if vm.pending_exception.is_some() {
                    return;
                }
                values[j] = values[j - 1].clone();
                j -= 1;
            }
            values[j] = item;
            if vm.pending_exception.is_some() {
                return;
            }
        }
        return;
    }

    let mid = lo + len / 2;
    merge_sort_values(vm, values, scratch, lo, mid, cmp);
    if vm.pending_exception.is_some() {
        return;
    }
    merge_sort_values(vm, values, scratch, mid, hi, cmp);
    if vm.pending_exception.is_some() {
        return;
    }

    let mut left = lo;
    let mut right = mid;
    let mut out = lo;
    while left < mid && right < hi {
        if compare_sort_values(vm, cmp, &values[left], &values[right]) != Ordering::Greater {
            scratch[out] = values[left].clone();
            left += 1;
        } else {
            scratch[out] = values[right].clone();
            right += 1;
        }
        if vm.pending_exception.is_some() {
            return;
        }
        out += 1;
    }
    while left < mid {
        scratch[out] = values[left].clone();
        left += 1;
        out += 1;
    }
    while right < hi {
        scratch[out] = values[right].clone();
        right += 1;
        out += 1;
    }
    for idx in lo..hi {
        values[idx] = scratch[idx].clone();
    }
}

fn compare_sort_values(vm: &mut Vm, cmp: &JsValue, a: &JsValue, b: &JsValue) -> Ordering {
    let result = call_callback(vm, cmp, &[a.clone(), b.clone()]);
    if vm.pending_exception.is_some() {
        return Ordering::Equal;
    }
    let n = result.to_number();
    if n.is_nan() || n == 0.0 {
        Ordering::Equal
    } else if n < 0.0 {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

pub fn array_fill(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let this_obj = match coerce_array_like_this(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let len = match array_like_length(vm, &this_obj) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    let start_num = match args.get(1) {
        Some(v) => to_number_vm(vm, v),
        None => 0.0,
    };
    if vm.pending_exception.is_some() {
        JsValue::Undefined
    } else {
        let end_num = match args.get(2) {
            None | Some(JsValue::Undefined) => len as f64,
            Some(v) => to_number_vm(vm, v),
        };
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let start = resolve_index(start_num, len);
        let end = resolve_index(end_num, len);
        for i in start..end {
            // §22.1.3.6 step 11.b: Set(O, Pk, value, true) — invokes setters and
            // must propagate any exception they throw.
            if !vm.set_property_or_throw(&this_obj, &alloc::format!("{}", i), value.clone()) {
                return JsValue::Undefined;
            }
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
        }
        this_obj
    }
}

pub fn array_copy_within(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    let this_obj = match coerce_array_like_this(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let len = match array_like_length(vm, &this_obj) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let target_num = match args.first() {
        Some(v) => to_number_vm(vm, v),
        None => 0.0,
    };
    let start_num = match args.get(1) {
        Some(v) => to_number_vm(vm, v),
        None => 0.0,
    };
    if vm.pending_exception.is_some() {
        JsValue::Undefined
    } else {
        let end_num = match args.get(2) {
            None | Some(JsValue::Undefined) => len as f64,
            Some(v) => to_number_vm(vm, v),
        };
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let target = resolve_index(target_num, len);
        let start = resolve_index(start_num, len);
        let end = resolve_index(end_num, len);
        let count = end.saturating_sub(start).min(len.saturating_sub(target));
        let descending = start < target && target < start + count;
        if descending {
            for offset in (0..count).rev() {
                let from_idx = start + offset;
                let to_idx = target + offset;
                if array_like_has_index(vm, &this_obj, from_idx).unwrap_or(false) {
                    let value =
                        vm.get_property_invoking_getter(&this_obj, &alloc::format!("{}", from_idx));
                    if let Some(exc) = vm.last_exception.take() {
                        vm.pending_exception = Some(exc);
                    }
                    if vm.pending_exception.is_some() {
                        return JsValue::Undefined;
                    }
                    if !vm.set_property_or_throw(&this_obj, &alloc::format!("{}", to_idx), value) {
                        return JsValue::Undefined;
                    }
                } else {
                    if !vm.delete_property_or_throw(&this_obj, &alloc::format!("{}", to_idx)) {
                        return JsValue::Undefined;
                    }
                }
            }
        } else {
            for offset in 0..count {
                let from_idx = start + offset;
                let to_idx = target + offset;
                if array_like_has_index(vm, &this_obj, from_idx).unwrap_or(false) {
                    let value =
                        vm.get_property_invoking_getter(&this_obj, &alloc::format!("{}", from_idx));
                    if let Some(exc) = vm.last_exception.take() {
                        vm.pending_exception = Some(exc);
                    }
                    if vm.pending_exception.is_some() {
                        return JsValue::Undefined;
                    }
                    if !vm.set_property_or_throw(&this_obj, &alloc::format!("{}", to_idx), value) {
                        return JsValue::Undefined;
                    }
                } else {
                    if !vm.delete_property_or_throw(&this_obj, &alloc::format!("{}", to_idx)) {
                        return JsValue::Undefined;
                    }
                }
            }
        }
        this_obj
    }
}

// ═══════════════════════════════════════════════════════════
// Non-mutating / accessor methods
// ═══════════════════════════════════════════════════════════

pub fn array_index_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[1]) else { return JsValue::Undefined };
    if let Some(at) = super::dense::position(vm, args, |a, b| a.strict_eq(b)) {
        return JsValue::Number(at.map_or(-1.0, |at| at as f64));
    }
    let (_this_obj, len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if len == 0 {
        return JsValue::Number(-1.0);
    }
    let search = args.first().cloned().unwrap_or(JsValue::Undefined);
    let from_raw = args.get(1).map(|v| v.to_number()).unwrap_or(0.0);
    if from_raw.is_infinite() && from_raw > 0.0 {
        return JsValue::Number(-1.0);
    }
    let from = if from_raw < 0.0 {
        let r = len as f64 + from_raw;
        if r < 0.0 {
            0usize
        } else {
            r as usize
        }
    } else {
        (from_raw as usize).min(len)
    };
    for (idx, val) in &entries {
        if *idx >= from && val.strict_eq(&search) {
            return JsValue::Number(*idx as f64);
        }
    }
    JsValue::Number(-1.0)
}

pub fn array_last_index_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[1]) else { return JsValue::Undefined };
    let (_this_obj, len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if len == 0 {
        return JsValue::Number(-1.0);
    }
    let search = args.first().cloned().unwrap_or(JsValue::Undefined);
    let from_raw = args
        .get(1)
        .map(|v| v.to_number())
        .unwrap_or(len as f64 - 1.0);
    let from = if from_raw < 0.0 {
        let r = len as f64 + from_raw;
        if r < 0.0 {
            return JsValue::Number(-1.0);
        }
        r as usize
    } else if from_raw.is_infinite() || from_raw >= len as f64 {
        len - 1
    } else {
        from_raw as usize
    };
    for (idx, val) in entries.iter().rev() {
        if *idx <= from && val.strict_eq(&search) {
            return JsValue::Number(*idx as f64);
        }
    }
    JsValue::Number(-1.0)
}

pub fn array_includes(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let same = |a: &JsValue, b: &JsValue| a.strict_eq(b)
        || matches!((a, b), (JsValue::Number(a), JsValue::Number(b)) if a.is_nan() && b.is_nan());
    if let Some(at) = super::dense::position(vm, args, same) {
        return JsValue::Bool(at.is_some());
    }
    let (_this_obj, len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if len == 0 {
        return JsValue::Bool(false);
    }
    let search = args.first().cloned().unwrap_or(JsValue::Undefined);
    // §22.1.3.13 step 4: ToInteger(fromIndex). Must invoke valueOf/Symbol.toPrimitive
    // and propagate exceptions.
    let from = match args.get(1) {
        None | Some(JsValue::Undefined) => 0,
        Some(v) => {
            let n = to_number_vm(vm, v);
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            resolve_index(n, len)
        }
    };
    for (idx, val) in &entries {
        if *idx < from {
            continue;
        }
        if val.strict_eq(&search) {
            return JsValue::Bool(true);
        }
        if let (JsValue::Number(a_n), JsValue::Number(s_n)) = (val, &search) {
            if a_n.is_nan() && s_n.is_nan() {
                return JsValue::Bool(true);
            }
        }
    }
    JsValue::Bool(false)
}

pub fn array_join(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(array) = this_array(vm) else { return join_elements(vm, args) };
    let id = Rc::as_ptr(&array) as usize;
    if vm.joining_arrays.contains(&id) {
        return JsValue::String(String::new().into());
    }
    vm.joining_arrays.push(id);
    let result = join_elements(vm, args);
    vm.joining_arrays.pop();
    result
}

fn join_elements(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }
    // §22.1.3.15: ToString(separator). If separator is undefined → ",".
    let sep = match args.first() {
        Some(JsValue::Undefined) | None => String::from(","),
        Some(v) => match to_string_vm(vm, v) {
            Some(s) => s,
            None => return JsValue::Undefined,
        },
    };

    if let Some(arr) = this_array(vm) {
        let entries: alloc::vec::Vec<(usize, JsValue)> = {
            let a = arr.borrow();
            let len = a.length;
            (0..len)
                .map(|i| (i, a.elements.get(&i).cloned().unwrap_or(JsValue::Undefined)))
                .collect()
        };
        let len = entries.len();
        let mut out = String::new();
        for (i, el) in entries.into_iter() {
            if i > 0 {
                crate::units::append(&mut out, &sep);
            }
            match el {
                JsValue::Undefined | JsValue::Null => {}
                other => {
                    // ToString(element) — must invoke Symbol.toPrimitive /
                    // toString / valueOf and propagate any exceptions.
                    let s = match to_string_vm(vm, &other) {
                        Some(s) => s,
                        None => return JsValue::Undefined,
                    };
                    crate::units::append(&mut out, &s);
                }
            }
        }
        let _ = len; // silence unused if compiled out
        JsValue::String(out.into())
    } else {
        let this = vm.current_this.clone();
        let Some(len) = array_like_length(vm, &this) else { return JsValue::Undefined };
        let mut out = String::new();
        for index in 0..len {
            if index > 0 {
                crate::units::append(&mut out, &sep);
            }
            let element = vm.get_property_invoking_getter(&this, &alloc::format!("{index}"));
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if !element.is_nullish() {
                let Some(text) = to_string_vm(vm, &element) else { return JsValue::Undefined };
                crate::units::append(&mut out, &text);
            }
        }
        JsValue::String(out.into())
    }
}

/// `ToString(value)` abstract operation that invokes Symbol.toPrimitive,
/// toString and valueOf as needed and propagates exceptions through
/// `pending_exception`. Returns `None` if an exception is pending.
fn to_string_vm(vm: &mut Vm, value: &JsValue) -> Option<String> {
    if super::is_symbol_value(value) {
        let err = vm.make_type_error("Cannot convert a Symbol value to a string");
        vm.throw_native(err);
        return None;
    }
    match value {
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
            let prim = vm.to_primitive_for_op(value.clone(), "string");
            if vm.pending_exception.is_some() {
                return None;
            }
            if super::is_symbol_value(&prim) {
                let err = vm.make_type_error("Cannot convert a Symbol value to a string");
                vm.throw_native(err);
                return None;
            }
            Some(prim.to_js_string())
        }
        _ => Some(value.to_js_string()),
    }
}

pub fn array_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(copy) = super::dense::slice(vm, args) {
        return copy;
    }
    let (this_obj, len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let start_num = match args.first() {
        Some(v) => to_number_vm(vm, v),
        None => 0.0,
    };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let end_num = match args.get(1) {
        None | Some(JsValue::Undefined) => len as f64,
        Some(v) => to_number_vm(vm, v),
    };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let start = resolve_index(start_num, len);
    let end = resolve_index(end_num, len);
    let result = match array_species_create(vm, &this_obj, end.saturating_sub(start)) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if start < end {
        for (idx, val) in entries {
            if idx >= start && idx < end {
                if !concat_define_result_index(vm, &result, idx - start, val) {
                    return JsValue::Undefined;
                }
            }
        }
    }
    concat_set_result_length(&result, end.saturating_sub(start));
    result
}

fn observe_array_species_create(vm: &mut Vm, original: &JsValue) -> bool {
    let ctor = vm.get_property_invoking_getter(original, "constructor");
    if vm.pending_exception.is_some() {
        return false;
    }
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return false;
    }
    if matches!(
        ctor,
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
    ) {
        let _species = vm.get_property_invoking_getter(&ctor, native_symbol::WELL_KNOWN_SPECIES);
        if vm.pending_exception.is_some() {
            return false;
        }
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return false;
        }
    }
    true
}

pub(crate) fn is_array_value(vm: &mut Vm, value: &JsValue) -> Option<bool> {
    match value {
        JsValue::Array(array) => {
            let array = array.borrow();
            Some(array.prototype.as_ref().is_none_or(|proto| !vm.is_list_prototype(proto)))
        }
        JsValue::Object(obj) => {
            if obj.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return match native_proxy::proxy_target(value) {
                    Some(target) => is_array_value(vm, &target),
                    None => {
                        let err = vm.make_type_error("Cannot perform 'IsArray' on a revoked Proxy");
                        vm.throw_native(err);
                        None
                    }
                };
            }
            Some(false)
        }
        _ => Some(false),
    }
}

fn is_ordinary_array_ctor(vm: &Vm, ctor: &JsValue) -> bool {
    matches!(ctor, JsValue::Function(ctor)
        if ctor.borrow().prototype.as_ref().is_some_and(|proto| Rc::ptr_eq(proto, &vm.array_proto)))
}

/// The greatest length of any list, and of an array.
const MAX_LENGTH: usize = (1 << 53) - 1;
const MAX_ARRAY_LENGTH: usize = u32::MAX as usize;

fn plain_result(vm: &mut Vm, length: usize) -> Option<JsValue> {
    if length > MAX_ARRAY_LENGTH {
        let error = vm.make_range_error("Invalid array length");
        vm.throw_native(error);
        return None;
    }
    Some(JsValue::Array(Rc::new(RefCell::new(JsArray { length, ..JsArray::new() }))))
}

pub(super) fn array_species_create(vm: &mut Vm, original: &JsValue, length: usize) -> Option<JsValue> {
    if matches!(original, JsValue::Array(array) if super::dense::usual_species(vm, &array.borrow())) {
        return Some(JsValue::Array(Rc::new(RefCell::new(JsArray { length, ..JsArray::new() }))));
    }
    let is_array = is_array_value(vm, original)?;
    if !is_array {
        return plain_result(vm, length);
    }

    let ctor = vm.get_property_invoking_getter(original, "constructor");
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return None;
    }

    let ordinary = is_ordinary_array_ctor(vm, &ctor);
    let species = match ctor {
        JsValue::Undefined => JsValue::Undefined,
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
            let species = vm.get_property_invoking_getter(&ctor, native_symbol::WELL_KNOWN_SPECIES);
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
            }
            if vm.pending_exception.is_some() {
                return None;
            }
            species
        }
        _ => {
            let err = vm.make_type_error("Array constructor is not an object");
            vm.throw_native(err);
            return None;
        }
    };

    match species {
        ref species if ordinary && is_ordinary_array_ctor(vm, species) => {
            Some(JsValue::Array(Rc::new(RefCell::new(JsArray { length, ..JsArray::new() }))))
        }
        JsValue::Undefined | JsValue::Null => {
            plain_result(vm, length)
        }
        _ => {
            let Some(result) =
                vm.construct_value(&species, &[JsValue::Number(length as f64)], &species)
            else {
                let err = vm.make_type_error("Array species is not a constructor");
                vm.throw_native(err);
                return None;
            };
            Some(result)
        }
    }
}

fn wrap_primitive_for_concat(vm: &Vm, value: &JsValue) -> JsValue {
    let mut obj = JsObject::new();
    match value {
        JsValue::Bool(b) => {
            obj.prototype = Some(vm.boolean_proto.clone());
            obj.internal_tag = Some(String::from("__boolean__"));
            obj.primitive_value = Some(Box::new(JsValue::Bool(*b)));
        }
        JsValue::Number(n) => {
            obj.prototype = Some(vm.number_proto.clone());
            obj.internal_tag = Some(String::from("__number__"));
            obj.primitive_value = Some(Box::new(JsValue::Number(*n)));
        }
        JsValue::String(s) => {
            obj.prototype = Some(vm.string_proto.clone());
            obj.internal_tag = Some(String::from("__string__"));
            obj.primitive_value = Some(Box::new(JsValue::String(s.clone())));
        }
        JsValue::BigInt(bi) => {
            obj.prototype = Some(vm.bigint_proto.clone());
            obj.primitive_value = Some(Box::new(JsValue::BigInt(bi.clone())));
        }
        _ => return value.clone(),
    }
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

fn has_concat_property(vm: &mut Vm, value: &JsValue, key: &str) -> Option<bool> {
    if let Some(listed) = vm.lists_index(value, key) {
        return Some(listed);
    }
    match value {
        JsValue::Array(arr) => {
            if let Some(idx) = super::try_parse_index(key) {
                let arr = arr.borrow();
                if arr.has(idx) || arr.properties.contains_key(key) {
                    return Some(true);
                }
                let proto = array_effective_proto_value(vm, &arr);
                return Some(
                    !proto.is_null() && !vm.get_property_with_proto(&proto, key).is_undefined(),
                );
            }
            Some(
                key == "length"
                    || arr.borrow().properties.contains_key(key)
                    || vm.array_proto.borrow().has(key),
            )
        }
        JsValue::Object(obj) if obj.borrow().primitive_value.is_some() => {
            let o = obj.borrow();
            if let Some(prim) = &o.primitive_value {
                if let JsValue::String(s) = prim.as_ref() {
                    return Some(
                        key == "length"
                            || super::try_parse_index(key)
                                .is_some_and(|idx| idx < s.unit_len())
                            || o.has(key),
                    );
                }
            }
            Some(o.has(key))
        }
        JsValue::Object(obj) => {
            if let Some(idx) = super::try_parse_index(key) {
                let borrowed = obj.borrow();
                if borrowed.internal_tag.as_deref()
                    == Some(crate::vm::native_typed_array::TYPED_ARRAY_TAG)
                {
                    return Some(
                        crate::vm::native_typed_array::typed_array_get_index(&borrowed, idx)
                            .is_some(),
                    );
                }
            }
            if obj.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return vm.has_property(value, key);
            }
            Some(obj.borrow().has(key))
        }
        JsValue::Function(f) => {
            let func = f.borrow();
            Some(func.own_props.contains_key(key) || vm.function_proto.borrow().has(key))
        }
        _ => Some(false),
    }
}

fn is_concat_spreadable(vm: &mut Vm, value: &JsValue) -> Option<bool> {
    match value {
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
            let spreadable = vm.get_property_invoking_getter(
                value,
                native_symbol::WELL_KNOWN_IS_CONCAT_SPREADABLE,
            );
            if vm.pending_exception.is_some() {
                return None;
            }
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
                return None;
            }
            if !matches!(spreadable, JsValue::Undefined) {
                return Some(spreadable.to_boolean());
            }
            if matches!(value, JsValue::Object(obj) if obj.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG))
            {
                if let Some(target) = native_proxy::proxy_target(value) {
                    return is_array_value(vm, &target);
                }
                let err = vm.make_type_error("Cannot perform 'IsArray' on a revoked Proxy");
                vm.throw_native(err);
                return None;
            }
            is_array_value(vm, value)
        }
        _ => Some(false),
    }
}

fn array_species_create_concat(vm: &mut Vm, original: &JsValue) -> Option<JsValue> {
    if !matches!(original, JsValue::Array(_)) {
        return Some(JsValue::Array(Rc::new(RefCell::new(JsArray::new()))));
    }
    let ctor = vm.get_property_invoking_getter(original, "constructor");
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return None;
    }
    let ordinary = is_ordinary_array_ctor(vm, &ctor);
    let species = match ctor {
        JsValue::Undefined => JsValue::Undefined,
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
            let species = vm.get_property_invoking_getter(&ctor, native_symbol::WELL_KNOWN_SPECIES);
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
            }
            if vm.pending_exception.is_some() {
                return None;
            }
            species
        }
        _ => {
            let err = vm.make_type_error("Array constructor is not an object");
            vm.throw_native(err);
            return None;
        }
    };
    match species {
        ref species if ordinary && is_ordinary_array_ctor(vm, species) => {
            Some(JsValue::Array(Rc::new(RefCell::new(JsArray::new()))))
        }
        JsValue::Undefined | JsValue::Null => {
            Some(JsValue::Array(Rc::new(RefCell::new(JsArray::new()))))
        }
        _ => {
            if !vm.construct_with_new_target(&species, &[JsValue::Number(0.0)], &species) {
                let err = vm.make_type_error("Array species is not a constructor");
                vm.throw_native(err);
                return None;
            }
            Some(vm.stack.pop().unwrap_or(JsValue::Undefined))
        }
    }
}

pub(super) fn concat_define_result_index(vm: &mut Vm, target: &JsValue, index: usize, value: JsValue) -> bool {
    let name = || alloc::format!("{}", index);
    match target {
        JsValue::Array(arr) => {
            let mut arr = arr.borrow_mut();
            let non_extensible = arr.properties.has(&crate::table::NON_EXTENSIBLE);
            if non_extensible && !arr.has(index) {
                let err = vm.make_type_error("Cannot define property on non-extensible array");
                vm.throw_native(err);
                return false;
            }
            arr.set(index, value);
            true
        }
        JsValue::Object(obj) => {
            let key = name();
            let mut obj = obj.borrow_mut();
            let non_extensible = obj.properties.has(&crate::table::NON_EXTENSIBLE);
            if let Some(existing) = obj.properties.get(&key) {
                if !existing.configurable {
                    let err = vm.make_type_error("Cannot define property on target object");
                    vm.throw_native(err);
                    return false;
                }
            } else if non_extensible {
                let err = vm.make_type_error("Cannot define property on non-extensible object");
                vm.throw_native(err);
                return false;
            }
            obj.properties.insert(key, Property::data(value));
            true
        }
        JsValue::Function(f) => {
            let key = name();
            let mut func = f.borrow_mut();
            if !func.own_props.contains_key(&key)
                && matches!(
                    func.own_props.get("__non_extensible__"),
                    Some(JsValue::Bool(true))
                )
            {
                let err = vm.make_type_error("Cannot define property on non-extensible object");
                vm.throw_native(err);
                return false;
            }
            func.own_props.insert(key, value);
            true
        }
        _ => {
            let err = vm.make_type_error("Concat result is not an object");
            vm.throw_native(err);
            false
        }
    }
}

pub(super) fn concat_set_result_length(target: &JsValue, length: usize) {
    match target {
        JsValue::Array(arr) => arr.borrow_mut().length = length,
        JsValue::Object(obj) => {
            obj.borrow_mut().properties.insert(
                String::from("length"),
                Property::data(JsValue::Number(length as f64)),
            );
        }
        JsValue::Function(f) => {
            f.borrow_mut()
                .own_props
                .insert(String::from("length"), JsValue::Number(length as f64));
        }
        _ => {}
    }
}

fn collect_numeric_keys_from_object(obj: &Rc<RefCell<JsObject>>, len: usize, out: &mut Vec<usize>) {
    let o = obj.borrow();
    for key in o.properties.keys() {
        if let Some(idx) = super::try_parse_index(key) {
            if idx < len {
                out.push(idx);
            }
        }
    }
    let proto = o.prototype.clone();
    drop(o);
    if let Some(proto) = proto {
        collect_numeric_keys_from_object(&proto, len, out);
    }
}

fn collect_numeric_keys_from_value(vm: &mut Vm, value: &JsValue, len: usize, out: &mut Vec<usize>) {
    match value {
        JsValue::Array(arr) => {
            let a = arr.borrow();
            for idx in a.elements.keys() {
                if *idx < len {
                    out.push(*idx);
                }
            }
            for key in a.properties.keys() {
                if let Some(idx) = super::try_parse_index(key) {
                    if idx < len {
                        out.push(idx);
                    }
                }
            }
            drop(a);
            collect_numeric_keys_from_object(&vm.array_proto, len, out);
        }
        JsValue::Object(obj) => {
            if obj.borrow().internal_tag.as_deref()
                == Some(crate::vm::native_typed_array::TYPED_ARRAY_TAG)
            {
                let borrowed = obj.borrow();
                for idx in 0..len {
                    if crate::vm::native_typed_array::typed_array_get_index(&borrowed, idx)
                        .is_some()
                    {
                        out.push(idx);
                    }
                }
                return;
            }
            if obj.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                if let Some(keys) = native_proxy::proxy_own_keys(vm, value) {
                    for key in keys {
                        if let Some(idx) = super::try_parse_index(&key) {
                            if idx < len {
                                out.push(idx);
                            }
                        }
                    }
                }
            } else {
                collect_numeric_keys_from_object(obj, len, out);
            }
        }
        JsValue::Function(f) => {
            let func = f.borrow();
            for key in func.own_props.keys() {
                if let Some(idx) = super::try_parse_index(key) {
                    if idx < len {
                        out.push(idx);
                    }
                }
            }
            drop(func);
            collect_numeric_keys_from_object(&vm.function_proto, len, out);
        }
        _ => {}
    }
}

fn concat_sparse_indices(vm: &mut Vm, value: &JsValue, len: usize) -> Option<Vec<usize>> {
    if len <= SPARSE_INDEX_SCAN_THRESHOLD {
        return None;
    }
    let mut indices = Vec::new();
    collect_numeric_keys_from_value(vm, value, len, &mut indices);
    indices.sort_unstable();
    indices.dedup();
    Some(indices)
}

fn concat_append_spread(
    vm: &mut Vm,
    result: &JsValue,
    next_index: &mut usize,
    value: &JsValue,
) -> bool {
    let len_val = vm.get_property_invoking_getter(value, "length");
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return false;
    }
    let len = to_length_vm(vm, &len_val);
    if vm.pending_exception.is_some() {
        return false;
    }
    if *next_index > MAX_SAFE_INTEGER_LEN.saturating_sub(len) {
        let err = vm.make_type_error("Invalid array length");
        vm.throw_native(err);
        return false;
    }
    if let Some(indices) = concat_sparse_indices(vm, value, len) {
        for idx in indices {
            let key = alloc::format!("{}", idx);
            let entry = vm.get_property_invoking_getter(value, &key);
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
            }
            if vm.pending_exception.is_some() {
                return false;
            }
            if !concat_define_result_index(vm, result, *next_index + idx, entry) {
                return false;
            }
        }
        *next_index += len;
        return true;
    }
    for idx in 0..len {
        let key = alloc::format!("{}", idx);
        if !has_concat_property(vm, value, &key).unwrap_or(false) {
            *next_index += 1;
            continue;
        }
        let entry = vm.get_property_invoking_getter(value, &key);
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
        }
        if vm.pending_exception.is_some() {
            return false;
        }
        if !concat_define_result_index(vm, result, *next_index, entry) {
            return false;
        }
        *next_index += 1;
    }
    true
}

pub fn array_concat(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(joined) = super::dense::concat(vm, args) {
        return joined;
    }
    if !require_object_coercible(vm) {
        return JsValue::Undefined;
    }

    let this_val = match &vm.current_this {
        JsValue::Bool(_) | JsValue::Number(_) | JsValue::String(_) | JsValue::BigInt(_) => {
            wrap_primitive_for_concat(vm, &vm.current_this.clone())
        }
        _ => vm.current_this.clone(),
    };
    let result = match array_species_create(vm, &this_val, 0) {
        Some(result) => result,
        None => return JsValue::Undefined,
    };
    let this_spreadable = is_concat_spreadable(vm, &this_val);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let mut next_index = 0usize;
    match this_spreadable {
        Some(true) => {
            if !concat_append_spread(vm, &result, &mut next_index, &this_val) {
                return JsValue::Undefined;
            }
        }
        Some(false) => {
            if !concat_define_result_index(vm, &result, next_index, this_val) {
                return JsValue::Undefined;
            }
            next_index += 1;
        }
        None => return JsValue::Undefined,
    }

    for arg in args {
        match is_concat_spreadable(vm, arg) {
            Some(true) => {
                if !concat_append_spread(vm, &result, &mut next_index, arg) {
                    return JsValue::Undefined;
                }
            }
            Some(false) => {
                if !concat_define_result_index(vm, &result, next_index, arg.clone()) {
                    return JsValue::Undefined;
                }
                next_index += 1;
            }
            None => return JsValue::Undefined,
        }
    }
    concat_set_result_length(&result, next_index);
    result
}

pub fn array_flat(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // The receiver may be an arguments object or another array-like. Nested
    // values, in contrast, are flattened only if they are actual arrays.
    let Some((source, length)) = this_array_like_len(vm) else { return JsValue::Undefined };
    let depth = match args.first() {
        None | Some(JsValue::Undefined) => 1,
        Some(value) => to_number_vm(vm, value) as usize,
    };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let Some(result) = array_species_create(vm, &source, 0) else { return JsValue::Undefined };
    // An explicit traversal stack avoids recursive native calls on deep arrays
    // and lets us release each borrow before a getter executes JavaScript.
    let sparse = concat_sparse_indices(vm, &source, length);
    let mut stack = vec![(source, 0usize, length, depth, sparse)];
    let mut output = 0usize;
    while let Some((source, cursor, len, depth, sparse)) = stack.last_mut() {
        let index = match sparse {
            Some(indices) => indices.get(*cursor).copied(),
            None => (*cursor < *len).then_some(*cursor),
        };
        let Some(index) = index else {
            stack.pop();
            continue;
        };
        *cursor += 1;
        match array_like_has_index(vm, source, index) {
            Some(true) => {}
            Some(false) => continue,
            None => return JsValue::Undefined,
        }
        let value = vm.get_property_invoking_getter(source, &alloc::format!("{index}"));
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
        }
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if *depth > 0 && matches!(value, JsValue::Array(_)) {
            let next_depth = *depth - 1;
            if stack.len() >= 4096 {
                let err = vm.make_range_error("Maximum flattening depth exceeded");
                vm.throw_native(err);
                return JsValue::Undefined;
            }
            let Some(len) = array_like_length(vm, &value) else { return JsValue::Undefined };
            let sparse = concat_sparse_indices(vm, &value, len);
            stack.push((value, 0, len, next_depth, sparse));
        } else {
            if !concat_define_result_index(vm, &result, output, value) {
                return JsValue::Undefined;
            }
            output += 1;
        }
    }
    result
}

pub fn array_at(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this_obj = match coerce_array_like_this(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let len = match array_like_length(vm, &this_obj) {
        Some(v) => v as i64,
        None => return JsValue::Undefined,
    };
    let idx_val = args.first().cloned().unwrap_or(JsValue::Undefined);
    let idx = to_number_vm(vm, &idx_val) as i64;
    if vm.pending_exception.is_some() {
        JsValue::Undefined
    } else {
        let actual = if idx < 0 { len + idx } else { idx };
        if actual >= 0 && actual < len {
            vm.get_property_invoking_getter(&this_obj, &alloc::format!("{}", actual))
        } else {
            JsValue::Undefined
        }
    }
}

pub fn array_to_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    array_join(vm, args)
}

// ═══════════════════════════════════════════════════════════
// Higher-order methods (map, filter, reduce, etc.)
// ═══════════════════════════════════════════════════════════

/// Public wrapper for call_callback — used by other native modules.
pub fn call_callback_pub(vm: &mut Vm, callback: &JsValue, args: &[JsValue]) -> JsValue {
    call_callback(vm, callback, args)
}

/// Helper: call a callback function with given args.
/// Propagates exceptions from last_exception to pending_exception.
fn call_callback(vm: &mut Vm, callback: &JsValue, args: &[JsValue]) -> JsValue {
    call_callback_with_this(vm, callback, &JsValue::Undefined, args)
}

/// Helper: call a callback function with an explicit `this` binding.
fn call_callback_with_this(vm: &mut Vm, callback: &JsValue, this_arg: &JsValue, args: &[JsValue]) -> JsValue {
    if !callback.is_function() {
        return JsValue::Undefined;
    }
    let result = vm.call_value(callback, args, this_arg.clone());
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    result
}

pub fn array_map(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    // ArraySpeciesCreate: RangeError if length > 2^32 - 1
    if len > 0xFFFF_FFFF {
        let err = vm.make_range_error("Invalid array length");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let result = match array_species_create(vm, &this_obj, len) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    for idx in 0..len {
        let Some(el) = present_element(vm, &this_obj, idx) else {
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            continue;
        };
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el, JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if !concat_define_result_index(vm, &result, idx, val) {
            return JsValue::Undefined;
        }
    }
    concat_set_result_length(&result, len);
    result
}

pub fn array_filter(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    let result = match array_species_create(vm, &this_obj, 0) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let mut to = 0usize;
    for idx in 0..len {
        let Some(el) = present_element(vm, &this_obj, idx) else {
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            continue;
        };
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el.clone(), JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if val.to_boolean() {
            if !concat_define_result_index(vm, &result, to, el) {
                return JsValue::Undefined;
            }
            to += 1;
        }
    }
    concat_set_result_length(&result, to);
    result
}

pub fn array_for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    for idx in 0..len {
        let Some(el) = present_element(vm, &this_obj, idx) else {
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            continue;
        };
        call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el, JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
    }
    JsValue::Undefined
}

pub fn array_reduce(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, _len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    let has_initial = args.len() > 1;
    if entries.is_empty() && !has_initial {
        let err = vm.make_type_error("Reduce of empty array with no initial value");
        vm.throw_native(err);
        return JsValue::Undefined;
    }

    let (start, mut acc) = if has_initial {
        (0, args[1].clone())
    } else {
        (1, entries[0].1.clone())
    };

    for &(idx, ref el) in &entries[start..] {
        acc = call_callback(
            vm,
            &callback,
            &[
                acc,
                el.clone(),
                JsValue::Number(idx as f64),
                this_obj.clone(),
            ],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
    }
    acc
}

pub fn array_reduce_right(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, _len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    let has_initial = args.len() > 1;
    if entries.is_empty() && !has_initial {
        let err = vm.make_type_error("Reduce of empty array with no initial value");
        vm.throw_native(err);
        return JsValue::Undefined;
    }

    let (skip_last, mut acc) = if has_initial {
        (false, args[1].clone())
    } else {
        (true, entries.last().unwrap().1.clone())
    };

    let iter = if skip_last {
        &entries[..entries.len() - 1]
    } else {
        &entries[..]
    };
    for &(idx, ref el) in iter.iter().rev() {
        acc = call_callback(
            vm,
            &callback,
            &[
                acc,
                el.clone(),
                JsValue::Number(idx as f64),
                this_obj.clone(),
            ],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
    }
    acc
}

pub fn array_find(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    for idx in 0..len {
        // Holes count as `undefined` here.
        let el = present_element(vm, &this_obj, idx).unwrap_or(JsValue::Undefined);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el.clone(), JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if val.to_boolean() {
            return el;
        }
    }
    JsValue::Undefined
}

pub fn array_find_index(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    for idx in 0..len {
        // Holes count as `undefined` here.
        let el = present_element(vm, &this_obj, idx).unwrap_or(JsValue::Undefined);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el, JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if val.to_boolean() {
            return JsValue::Number(idx as f64);
        }
    }
    JsValue::Number(-1.0)
}

pub fn array_some(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    for idx in 0..len {
        let Some(el) = present_element(vm, &this_obj, idx) else {
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            continue;
        };
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el, JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if val.to_boolean() {
            return JsValue::Bool(true);
        }
    }
    JsValue::Bool(false)
}

pub fn array_every(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, len) = match this_array_like_len(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    for idx in 0..len {
        let Some(el) = present_element(vm, &this_obj, idx) else {
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            continue;
        };
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el, JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if !val.to_boolean() {
            return JsValue::Bool(false);
        }
    }
    JsValue::Bool(true)
}

pub fn array_flat_map(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let (this_obj, _len, entries) = match this_array_like_entries(vm) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    if !require_callable(vm, &callback) {
        return JsValue::Undefined;
    }
    // §22.1.3.10 step 5: ArraySpeciesCreate(O, 0). The species lookup may
    // call user-defined getters or constructors that throw — propagate.
    let _species = match array_species_create(vm, &this_obj, 0) {
        Some(v) => v,
        None => return JsValue::Undefined,
    };
    let mut result = Vec::new();
    for (idx, el) in entries {
        let val = call_callback_with_this(
            vm,
            &callback,
            &this_arg,
            &[el, JsValue::Number(idx as f64), this_obj.clone()],
        );
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        match val {
            JsValue::Array(a) => {
                let inner = a.borrow();
                for (_, v) in inner.iter_entries() {
                    result.push(v.clone());
                }
            }
            _ => result.push(val),
        }
    }
    JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(result))))
}

// ═══════════════════════════════════════════════════════════
// Iterator-returning methods
// ═══════════════════════════════════════════════════════════

fn iterate(vm: &mut Vm, kind: IterKind) -> JsValue {
    match coerce_array_like_this(vm) {
        Some(list) => vm.iterator_over(Class::Array, Source::Indexed(list), kind),
        None => JsValue::Undefined,
    }
}

pub fn array_entries(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    iterate(vm, IterKind::Entries)
}

pub fn array_keys(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    iterate(vm, IterKind::Keys)
}

pub fn array_values(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    iterate(vm, IterKind::Values)
}

// ═══════════════════════════════════════════════════════════
// Array static methods
// ═══════════════════════════════════════════════════════════

pub fn array_is_array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(value) => match is_array_value(vm, value) {
            Some(is_array) => JsValue::Bool(is_array),
            None => JsValue::Undefined,
        },
        None => JsValue::Bool(false),
    }
}

fn collect_iterable_for_array_from(vm: &mut Vm, source: &JsValue) -> Option<Vec<JsValue>> {
    let iter_fn = vm.get_property_invoking_getter(source, native_symbol::WELL_KNOWN_ITERATOR);
    if matches!(iter_fn, JsValue::Empty) {
        return Some(Vec::new());
    }
    if vm.pending_exception.is_some() {
        return Some(Vec::new());
    }
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return Some(Vec::new());
    }
    if !iter_fn.is_function() {
        return None;
    }

    let iter = vm.call_value(&iter_fn, &[], source.clone());
    if matches!(iter, JsValue::Empty) {
        return Some(Vec::new());
    }
    if vm.pending_exception.is_some() {
        return Some(Vec::new());
    }
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return Some(Vec::new());
    }

    let mut items = Vec::new();
    for _ in 0..100_000 {
        let (value, has_more) = vm.iter_next_for(&iter);
        if matches!(value, JsValue::Empty) {
            return Some(Vec::new());
        }
        if vm.pending_exception.is_some() {
            return Some(Vec::new());
        }
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return Some(Vec::new());
        }
        if !has_more {
            return Some(items);
        }
        items.push(value);
    }

    vm.pending_exception =
        Some(vm.make_range_error("Array.from iterable produced too many values"));
    Some(Vec::new())
}

pub fn array_from(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ctor = vm.current_this.clone();
    match list_from(vm, args) {
        Some(elements) => make_through(vm, &ctor, elements),
        None => JsValue::Undefined,
    }
}

/// The values `from` collects, or `None` with an exception pending.
pub(super) fn list_from(vm: &mut Vm, args: &[JsValue]) -> Option<Vec<JsValue>> {
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let map_fn = args.get(1).filter(|arg| !arg.is_undefined()).cloned();
    let elements: Vec<JsValue> = match &source {
        JsValue::Array(a) => a.borrow().to_dense_vec(),
        JsValue::String(s) => s
            .chars()
            .map(|c| {
                let mut buf = String::new();
                buf.push(c);
                JsValue::String(buf.into())
            })
            .collect(),
        JsValue::Object(obj) => {
            let tag = obj.borrow().internal_tag.clone();
            match tag.as_deref() {
                Some(super::native_typed_array::TYPED_ARRAY_TAG) => {
                    let obj = obj.borrow();
                    let n = obj.get("length").to_number() as usize;
                    (0..n).map_while(|i| super::native_typed_array::typed_array_get_index(&obj, i)).collect()
                }
                _ => {
                    if let Some(iterated) = collect_iterable_for_array_from(vm, &source) {
                        if vm.pending_exception.is_some() {
                            return None;
                        }
                        iterated
                    } else {
                        let len = array_like_length(vm, &source)?;
                        if len > u32::MAX as usize {
                            vm.throw_native(vm.make_range_error("Invalid array length"));
                            return None;
                        }
                        if len > 0 {
                            let empty = obj.borrow().properties.len() <= 1 && obj.borrow().get("0").is_undefined();
                            let mut items = Vec::new();
                            for i in 0..len {
                                // `{ length }` has nothing to look up.
                                items.push(if empty { JsValue::Undefined } else { vm.get_property_invoking_getter(&source, &alloc::format!("{i}")) });
                                if vm.pending_exception.is_some() {
                                    return None;
                                }
                            }
                            items
                        } else {
                            Vec::new()
                        }
                    }
                }
            }
        }
        _ => Vec::new(),
    };
    if let Some(callback) = map_fn {
        let mut result = Vec::with_capacity(elements.len());
        for (i, el) in elements.iter().enumerate() {
            let this = args.get(2).cloned().unwrap_or(JsValue::Undefined);
            let val = call_callback_with_this(vm, &callback, &this, &[el.clone(), JsValue::Number(i as f64)]);
            if vm.pending_exception.is_some() { return None; }
            result.push(val);
        }
        Some(result)
    } else {
        Some(elements)
    }
}

pub fn array_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ctor = vm.current_this.clone();
    make_through(vm, &ctor, args.to_vec())
}

/// `Array.from` and `Array.of` fill an instance of the constructor they are
/// called on, e.g. a subclass (ECMAScript, 23.1.2).
fn make_through(vm: &mut Vm, ctor: &JsValue, elements: Vec<JsValue>) -> JsValue {
    if is_ordinary_array_ctor(vm, ctor) || !vm.is_constructable_value(ctor) {
        return JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(elements))));
    }
    let length = elements.len();
    let made = vm.construct_value(ctor, &[], ctor).unwrap_or(JsValue::Undefined);
    if let Some(error) = vm.last_exception.take() {
        vm.pending_exception = Some(error);
    }
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    for (index, element) in elements.into_iter().enumerate() {
        if !concat_define_result_index(vm, &made, index, element) {
            return JsValue::Undefined;
        }
    }
    if !matches!(made, JsValue::Array(_)) {
        vm.set_property_or_throw(&made, "length", JsValue::Number(length as f64));
    }
    made
}

#[cfg(test)]
#[test]
fn subclasses_and_proxies_keep_their_kind() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        class List extends Array { sum() { return this.reduce((a, b) => a + b, 0) } }
        const list = List.of(1, 2, 3);
        console.log(list.sum(), List.from([4, 5], x => x * 2).sum(), list.map(x => x + 1).sum(), list.filter(x => x > 1).sum(),
            list.slice(1) instanceof List, [].concat(list) instanceof List, Array.of(7).length, [1].map(x => x).constructor === Array);
        console.log(Array[Symbol.species] === Array, List[Symbol.species] === List, Object.getOwnPropertyNames(Array).includes('species'));
        const marked = [1]; marked[Symbol.for('m')] = 1; marked.z = 1;
        console.log(Reflect.ownKeys(marked).length, Object.getOwnPropertySymbols(marked).length, Object.getOwnPropertyNames(marked).sort().join());
        const view = new Proxy([8, 9], { get: (t, k, r) => Reflect.get(t, k, r) });
        console.log(Object.keys(view).join(), JSON.stringify(view), [...view].join(), Object.entries(view).join('|'));
        function A() {} function B() {}
        Object.setPrototypeOf(A, B);
        try { Object.setPrototypeOf(B, A) } catch (error) { console.log(error.name, B.missing) }
        view.push(1); view.sort((a, b) => b - a);
        const sorted = view.join(), isArray = view instanceof Array, cut = view.splice(1, 1, 5, 6).join(), after = view.join();
        console.log(sorted, isArray, cut, after, view.reverse().join(), Object.keys({ ...view }).join());
        const queue = [5, 6, 7]; const first = queue.shift(); queue.unshift(1, 2, 3); const like = { length: 2, 0: 'x', 1: 'y' };
        console.log(first, queue[3], '|', queue.length - 2, queue[1], '|', Array.prototype.join.call(like));
        class Shape {} class Own extends Error {} Own.prototype.name = 'Own';
        let target = { set value(v) { this.seen = v } }; Object.assign(target, { value: 1 });
        console.log(Object.keys(Shape.prototype).join(), target.seen === 1, Object.keys(new Error('m')).join(), new Own('oops').name, new Own('oops').message);
    "#);
    assert_eq!(engine.console_output(), [
        "6 18 9 5 true false 1 true", "true true false", "4 1 0,length,z", "0,1 [8,9] 8,9 0,8|1,9", "TypeError undefined",
        "9,8,1 true 8 9,5,6,1 1,6,5,9 0,1,2,3", "5 6 | 3 2 | x,y", " true  Own oops",
    ]);
}
