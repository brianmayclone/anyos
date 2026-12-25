//! Proxy — ES6+ meta-programming with full trap support.
//!
//! A Proxy wraps a target object and a handler object.
//! Traps: get, set, has, deleteProperty, ownKeys, getOwnPropertyDescriptor,
//! defineProperty, getPrototypeOf, setPrototypeOf, isExtensible,
//! preventExtensions, apply, construct.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::{native_fn, native_object, Vm};
use crate::value::*;

pub const PROXY_TAG: &str = "__proxy__";
const REFLECT_METADATA_KEY: &str = "__reflect_metadata__";
const REFLECT_CLASS_METADATA_SLOT: &str = "__class__";

// ═══════════════════════════════════════════════════════════
// Helper: invoke a trap function (works for both native and bytecode)
// ═══════════════════════════════════════════════════════════

fn invoke_trap(
    vm: &mut Vm,
    handler: &JsValue,
    trap_name: &str,
    args: &[JsValue],
) -> Result<Option<JsValue>, ()> {
    let trap_fn = handler.get_property(trap_name);
    if trap_fn.is_undefined() || trap_fn.is_null() {
        return Ok(None);
    }
    if !trap_fn.is_function() {
        return Ok(None);
    }
    let result = vm.call_value(&trap_fn, args, handler.clone());
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
    }
    if vm.pending_exception.is_some() {
        return Err(());
    }
    Ok(Some(result))
}

pub(super) fn get_target_handler(this: &JsValue) -> Option<(JsValue, JsValue)> {
    if let JsValue::Object(obj) = this {
        let o = obj.borrow();
        if o.internal_tag.as_deref() != Some(PROXY_TAG) {
            return None;
        }
        // The constructor stores them first.
        let slot = |at: usize, name: &str| match o.properties.at(at) {
            Some((key, property)) if &**key == name => property.value.clone(),
            _ => o.get(name),
        };
        let target = slot(0, "__target");
        let handler = slot(1, "__handler");
        if target.is_null() {
            return None;
        } // revoked
        Some((target, handler))
    } else {
        None
    }
}

/// A trap of integrity operations like `preventExtensions` that only gets the
/// target. `None` for other values, `Some(Err(target))` without such a trap.
pub fn proxy_integrity(vm: &mut Vm, value: &JsValue, trap: &str) -> Option<Result<bool, JsValue>> {
    let (target, handler) = get_target_handler(value)?;
    Some(match invoke_trap(vm, &handler, trap, &[target.clone()]) {
        Ok(Some(result)) => Ok(result.to_boolean()),
        Ok(None) => Err(target),
        Err(()) => Ok(false),
    })
}

pub fn proxy_target(proxy: &JsValue) -> Option<JsValue> {
    get_target_handler(proxy).map(|(target, _)| target)
}

// ═══════════════════════════════════════════════════════════
// Proxy constructor
// ═══════════════════════════════════════════════════════════

pub fn ctor_proxy(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let handler = args.get(1).cloned().unwrap_or(JsValue::Undefined);

    vm.proxies = true;
    let mut obj = JsObject::new();
    obj.internal_tag = Some(String::from(PROXY_TAG));
    obj.set_hidden(String::from("__target"), target);
    obj.set_hidden(String::from("__handler"), handler);
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

pub fn proxy_revocable(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let proxy = ctor_proxy(vm, args);
    let result = JsValue::new_object();
    result.set_property(String::from("proxy"), proxy.clone());
    result.set_property(String::from("revoke"), Vm::make_bound_native_callback("", proxy_revoke, alloc::vec![proxy]));
    result
}

fn proxy_revoke(_: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(JsValue::Object(proxy)) = args.first() {
        let mut proxy = proxy.borrow_mut();
        proxy.set_hidden(String::from("__target"), JsValue::Null);
        proxy.set_hidden(String::from("__handler"), JsValue::Null);
    }
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// Trap dispatch methods — called by the VM
// ═══════════════════════════════════════════════════════════

/// `handler.get(target, property, receiver)` trap.
pub fn proxy_get(vm: &mut Vm, proxy: &JsValue, key: &str) -> Option<JsValue> {
    proxy_get_for(vm, proxy, key, proxy)
}

/// `[[Get]]` reached with another receiver, as from an inheriting object.
pub fn proxy_get_for(vm: &mut Vm, proxy: &JsValue, key: &str, receiver: &JsValue) -> Option<JsValue> {
    let (target, handler) = get_target_handler(proxy)?;
    let args = [target.clone(), JsValue::String(String::from(key).into()), receiver.clone()];
    match invoke_trap(vm, &handler, "get", &args) {
        Ok(Some(val)) => Some(val),
        Ok(None) => Some(vm.get_for_receiver(&target, key, receiver)),
        Err(()) => None,
    }
}

/// `handler.set(target, property, value, receiver)` trap. Returns true if set succeeded.
pub fn proxy_set(vm: &mut Vm, proxy: &JsValue, key: &str, value: &JsValue) -> Option<bool> {
    proxy_set_for(vm, proxy, key, value, proxy)
}

pub fn proxy_set_for(
    vm: &mut Vm,
    proxy: &JsValue,
    key: &str,
    value: &JsValue,
    receiver: &JsValue,
) -> Option<bool> {
    let (target, handler) = get_target_handler(proxy)?;
    let args = [target.clone(), JsValue::String(String::from(key).into()), value.clone(), receiver.clone()];
    match invoke_trap(vm, &handler, "set", &args) {
        Ok(Some(result)) => Some(result.to_boolean()),
        Ok(None) => vm.set_for_receiver(&target, key, value, receiver),
        Err(()) => None,
    }
}

/// `handler.has(target, property)` trap.
pub fn proxy_has(vm: &mut Vm, proxy: &JsValue, key: &str) -> Option<bool> {
    let (target, handler) = get_target_handler(proxy)?;
    match invoke_trap(vm, &handler, "has", &[target.clone(), JsValue::String(String::from(key).into())]) {
        Ok(Some(result)) => Some(result.to_boolean()),
        Ok(None) => vm.has_property(&target, key),
        Err(()) => None,
    }
}

/// `handler.defineProperty(target, key, descriptor)` trap. Returns
/// `Some(true)` if the trap reported success, `Some(false)` on rejection,
/// or `None` if an exception is pending.
pub fn proxy_define_property(
    vm: &mut Vm,
    proxy: &JsValue,
    key: &str,
    descriptor: &JsValue,
) -> Option<bool> {
    let (target, handler) = get_target_handler(proxy)?;
    match invoke_trap(
        vm,
        &handler,
        "defineProperty",
        &[
            target.clone(),
            JsValue::String(String::from(key).into()),
            descriptor.clone(),
        ],
    ) {
        Ok(Some(result)) => Some(result.to_boolean()),
        Ok(None) => {
            let key = JsValue::String(String::from(key).into());
            super::native_object::define_own_property(vm, &[target, key, descriptor.clone()])
                .map(|done| done.is_ok())
        }
        Err(()) => None,
    }
}

/// `handler.ownKeys(target)` style — but invoked from contexts that need
/// proxy detection inline. Already exposed as `proxy_own_keys` above.
///
/// `handler.getPrototypeOf(target)` trap. Returns Some(value) if the proxy
/// produced one (either via the trap or by falling through to the target),
/// or None if an exception is pending.
pub fn proxy_get_prototype_of(vm: &mut Vm, proxy: &JsValue) -> Option<JsValue> {
    let (target, handler) = get_target_handler(proxy)?;
    match invoke_trap(vm, &handler, "getPrototypeOf", &[target.clone()]) {
        Ok(Some(val)) => Some(val),
        Ok(None) => {
            Some(native_object::object_get_prototype_of(vm, &[target]))
        }
        Err(()) => None,
    }
}

/// `handler.setPrototypeOf(target, prototype)` trap.
/// Returns Some(true) if the trap reported success, Some(false) on rejection,
/// or None if an exception is pending.
pub fn proxy_set_prototype_of(vm: &mut Vm, proxy: &JsValue, proto: &JsValue) -> Option<bool> {
    let (target, handler) = get_target_handler(proxy)?;
    match invoke_trap(
        vm,
        &handler,
        "setPrototypeOf",
        &[target.clone(), proto.clone()],
    ) {
        Ok(Some(result)) => Some(result.to_boolean()),
        Ok(None) => {
            // No trap — fall through to the default [[SetPrototypeOf]] on the target.
            if let JsValue::Object(t) = &target {
                let proto_rc = match proto {
                    JsValue::Object(p) => Some(p.clone()),
                    JsValue::Null => None,
                    _ => return Some(false),
                };
                Some(native_object::set_prototype_of_internal(vm, t, proto_rc))
            } else {
                Some(true)
            }
        }
        Err(()) => None,
    }
}

/// `handler.deleteProperty(target, property)` trap.
pub fn proxy_delete(vm: &mut Vm, proxy: &JsValue, key: &str) -> Option<bool> {
    let (target, handler) = get_target_handler(proxy)?;
    match invoke_trap(
        vm,
        &handler,
        "deleteProperty",
        &[target.clone(), JsValue::String(String::from(key).into())],
    ) {
        Ok(Some(result)) => Some(result.to_boolean()),
        Ok(None) => Some(target.delete_property(key)),
        Err(()) => None,
    }
}

/// Shared by hasOwnProperty, Object.hasOwn and descriptor reflection. The
/// internal proxy slots are never own properties of the proxied target.
pub fn proxy_descriptor(vm: &mut Vm, proxy: &JsValue, key: &str) -> JsValue {
    let mut current = proxy.clone();
    loop {
        let Some((target, handler)) = get_target_handler(&current) else {
            let error = vm.make_type_error("Cannot inspect a revoked proxy");
            vm.throw_native(error);
            return JsValue::Undefined;
        };
        let args = [target.clone(), JsValue::String(String::from(key).into())];
        match invoke_trap(vm, &handler, "getOwnPropertyDescriptor", &args) {
            Ok(Some(value @ (JsValue::Object(_) | JsValue::Undefined))) => return value,
            Ok(Some(_)) => {
                let error = vm.make_type_error("Invalid proxy property descriptor");
                vm.throw_native(error);
                return JsValue::Undefined;
            }
            Ok(None) if is_proxy(&target) => current = target,
            Ok(None) => return super::native_object::object_get_own_property_descriptor(vm, &args),
            Err(()) => return JsValue::Undefined,
        }
    }
}

pub fn is_proxy(value: &JsValue) -> bool {
    matches!(value, JsValue::Object(obj) if obj.borrow().internal_tag.as_deref() == Some(PROXY_TAG))
}

/// `handler.ownKeys(target)` trap.
pub fn proxy_own_keys(vm: &mut Vm, proxy: &JsValue) -> Option<Vec<JsStr>> {
    let (target, handler) = get_target_handler(proxy)?;
    match invoke_trap(vm, &handler, "ownKeys", &[target.clone()]) {
        Ok(Some(JsValue::Array(arr))) => {
            let a = arr.borrow();
            Some(a.elements.values().map(JsValue::to_js_text).collect())
        }
        Ok(Some(_)) => None,
        Ok(None) => {
            if let JsValue::Array(keys) = reflect_own_keys(vm, &[target]) {
                Some(keys.borrow().elements.values().map(JsValue::to_js_text).collect())
            } else {None}
        }
        Err(()) => None,
    }
}

/// What calling a proxy comes to.
pub(super) enum Applied {
    Result(JsValue),
    /// Without a trap the target is called directly.
    Target(JsValue),
    /// The error is pending.
    Threw,
    Revoked,
}

/// `handler.apply(target, thisArg, argumentsList)` trap (for function proxies).
pub(super) fn proxy_apply(vm: &mut Vm, proxy: &JsValue, this_arg: &JsValue, args: &[JsValue]) -> Applied {
    let Some((target, handler)) = get_target_handler(proxy) else { return Applied::Revoked };
    let list = JsValue::new_array(args.to_vec());
    match invoke_trap(vm, &handler, "apply", &[target.clone(), this_arg.clone(), list]) {
        Ok(Some(result)) => Applied::Result(result),
        Ok(None) => Applied::Target(target),
        Err(()) => Applied::Threw,
    }
}

/// `handler.construct(target, argumentsList, newTarget)` trap.
pub fn proxy_construct(
    vm: &mut Vm,
    proxy: &JsValue,
    args: &[JsValue],
    new_target: &JsValue,
) -> Option<JsValue> {
    let (target, handler) = get_target_handler(proxy)?;
    let args_array = JsValue::new_array(args.to_vec());
    match invoke_trap(
        vm,
        &handler,
        "construct",
        &[target.clone(), args_array, new_target.clone()],
    ) {
        Ok(Some(val)) => Some(val),
        Ok(None) => None, // Let normal new() handle it
        Err(()) => None,
    }
}

// ═══════════════════════════════════════════════════════════
// Reflect API
// ═══════════════════════════════════════════════════════════

fn metadata_slot_name(args: &[JsValue], idx: usize) -> String {
    match args.get(idx) {
        Some(v) if !v.is_null() && !v.is_undefined() => v.to_js_string(),
        _ => String::from(REFLECT_CLASS_METADATA_SLOT),
    }
}

fn get_metadata_root(target: &JsValue, create: bool) -> Option<JsValue> {
    match target {
        JsValue::Object(obj) => {
            let existing = obj.borrow().get(REFLECT_METADATA_KEY);
            if !existing.is_undefined() {
                return Some(existing);
            }
            if create {
                let root = JsValue::new_object();
                obj.borrow_mut()
                    .set_hidden(String::from(REFLECT_METADATA_KEY), root.clone());
                Some(root)
            } else {
                None
            }
        }
        JsValue::Function(func) => {
            let existing = func.borrow().own_props.get(REFLECT_METADATA_KEY).cloned();
            if existing.is_some() {
                return existing;
            }
            if create {
                let root = JsValue::new_object();
                func.borrow_mut()
                    .own_props
                    .insert(String::from(REFLECT_METADATA_KEY), root.clone());
                Some(root)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn get_metadata_bucket(target: &JsValue, slot: &str, create: bool) -> Option<JsValue> {
    let root = get_metadata_root(target, create)?;
    let existing = root.get_property(slot);
    if !existing.is_undefined() {
        return Some(existing);
    }
    if create {
        let bucket = JsValue::new_object();
        root.set_property(String::from(slot), bucket.clone());
        Some(bucket)
    } else {
        None
    }
}

fn target_prototype_value(target: &JsValue) -> JsValue {
    match target {
        JsValue::Object(obj) => match &obj.borrow().prototype {
            Some(proto) => JsValue::Object(proto.clone()),
            None => JsValue::Null,
        },
        JsValue::Function(func) => match &func.borrow().prototype {
            Some(proto) => JsValue::Object(proto.clone()),
            None => JsValue::Null,
        },
        _ => JsValue::Null,
    }
}

pub fn reflect_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let [target, JsValue::String(key), ..] = args {
        if let super::lookup::Found::Value(value) = vm.find_key(target, key) {
            return value;
        }
    }
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let key = match args.get(1) {
        Some(JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) => {
            let prim = vm.to_primitive_for_op(args[1].clone(), "string");
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            prim.to_js_string()
        }
        Some(v) => v.to_js_string(),
        None => String::new(),
    };
    let receiver = args.get(2).unwrap_or(&target).clone();
    vm.get_for_receiver(&target, &key, &receiver)
}

pub fn reflect_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let key = match args.get(1) {
        Some(JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) => {
            let prim = vm.to_primitive_for_op(args[1].clone(), "string");
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            prim.to_js_string()
        }
        Some(v) => v.to_js_string(),
        None => String::new(),
    };
    let value = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    let receiver = args.get(3).unwrap_or(&target).clone();
    JsValue::Bool(vm.set_for_receiver(&target, &key, &value, &receiver).unwrap_or(false))
}

pub fn reflect_has(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let key = match args.get(1) {
        Some(JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) => {
            let prim = vm.to_primitive_for_op(args[1].clone(), "string");
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            prim.to_js_string()
        }
        Some(v) => v.to_js_string(),
        None => String::new(),
    };
    JsValue::Bool(vm.has_property(&target, &key).unwrap_or(false))
}

pub fn reflect_delete_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let key = match args.get(1) {
        Some(JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) => {
            let prim = vm.to_primitive_for_op(args[1].clone(), "string");
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            prim.to_js_string()
        }
        Some(v) => v.to_js_string(),
        None => String::new(),
    };
    let deleted = target.delete_property(&key);
    vm.forget_global(&target, &key, deleted);
    JsValue::Bool(deleted)
}

pub fn reflect_own_keys(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    if is_proxy(&target) {
        let keys = proxy_own_keys(vm,&target).unwrap_or_default();
        return JsValue::new_array(keys.into_iter().map(JsValue::string).collect());
    }
    if let JsValue::Object(obj) = &target {
        // Reflect.ownKeys returns ALL own keys: string + symbol (ES2023 §26.1.11)
        let o = obj.borrow();
        let mut keys: Vec<JsValue> = o
            .own_property_names()
            .into_iter()
            .map(JsValue::string)
            .collect();
        keys.extend(o.own_symbol_keys().into_iter().map(JsValue::string));
        JsValue::new_array(keys)
    } else {
        let mut keys = Vec::new();
        for part in [
            native_object::object_get_own_property_names(vm, &[target.clone()]),
            native_object::object_get_own_property_symbols(vm, &[target]),
        ] {
            if let JsValue::Array(part) = part {
                keys.extend(part.borrow().to_dense_vec());
            }
        }
        JsValue::new_array(keys)
    }
}

pub fn reflect_apply(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let list = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    let Some(call_args) = super::native_function::array_like_to_vec(vm, &list) else {
        return JsValue::Undefined;
    };
    forward(vm, &target, this_arg, &call_args)
}

/// Let the calling native function end with the call of `target`. Script
/// functions leave a new frame, whose result takes the place of this one.
pub(super) fn forward(vm: &mut Vm, target: &JsValue, this_arg: JsValue, args: &[JsValue]) -> JsValue {
    vm.invoke_function(target, args, this_arg);
    vm.stack.pop().unwrap_or(JsValue::Empty)
}

// Reflect.construct receives array-like objects, including the `arguments` object
// forwarded by transpiled subclasses. Read the length once and indices in
// order so accessors and exceptions are observed before entering the callee.
fn reflect_arguments(vm: &mut Vm, list: &JsValue) -> Option<Vec<JsValue>> {
    if !matches!(list, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        let err = vm.make_type_error("Reflect argumentsList must be an object");
        vm.throw_native(err);
        return None;
    }
    let len = super::native_array::array_like_length(vm, list)?;
    // Bound a single dynamically assembled call before reserving its storage.
    if len > u16::MAX as usize {
        let err = vm.make_range_error("Too many arguments");
        vm.throw_native(err);
        return None;
    }
    let mut values = Vec::with_capacity(len);
    for i in 0..len {
        values.push(vm.get_property_invoking_getter(list, &alloc::format!("{i}")));
        if vm.pending_exception.is_some() {
            return None;
        }
    }
    Some(values)
}

pub fn reflect_construct(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().unwrap_or(&JsValue::Undefined);
    let new_target = args.get(2).unwrap_or(target);
    if !vm.is_constructable_value(target) || !vm.is_constructable_value(new_target) {
        let err = vm.make_type_error("Reflect.construct requires constructors");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let Some(call_args) = reflect_arguments(vm, args.get(1).unwrap_or(&JsValue::Undefined)) else {
        return JsValue::Undefined;
    };
    let value = vm.construct_value(target, &call_args, new_target);
    if let Some(exc) = vm.last_exception.take() {
        vm.throw_native(exc);
    }
    value.unwrap_or(JsValue::Undefined)
}

pub fn reflect_define_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    match target {
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
            super::native_object::define_own_property(vm, args)
                .map_or(JsValue::Undefined, |done| JsValue::Bool(done.is_ok()))
        }
        _ => {
            let err = vm.make_type_error("Reflect.defineProperty called on non-object");
            vm.throw_native(err);
            JsValue::Undefined
        }
    }
}

pub fn reflect_get_prototype_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Object(obj)) => {
            super::native_object::object_get_prototype_of(vm, &[JsValue::Object(obj.clone())])
        }
        Some(JsValue::Function(func)) => func
            .borrow()
            .object_proto
            .clone()
            .unwrap_or_else(|| JsValue::Object(vm.function_proto.clone())),
        _ => JsValue::Null,
    }
}

pub fn reflect_set_prototype_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let proto = args.get(1).cloned().unwrap_or(JsValue::Null);
    let new_proto = match &proto {
        JsValue::Object(p) => Some(JsValue::Object(p.clone())),
        JsValue::Array(a) => Some(JsValue::Array(a.clone())),
        JsValue::Function(f) => Some(JsValue::Function(f.clone())),
        JsValue::Null => None,
        _ => {
            let err = vm.make_type_error("Object prototype may only be an Object or null");
            vm.throw_native(err);
            return JsValue::Undefined;
        }
    };
    match &target {
        JsValue::Object(obj) => {
            super::native_object::object_set_prototype_of(vm, &[target.clone(), proto.clone()]);
            if vm.pending_exception.is_some() {
                JsValue::Undefined
            } else {
                JsValue::Bool(true)
            }
        }
        JsValue::Array(arr) => {
            let mut a = arr.borrow_mut();
            match new_proto {
                Some(proto) => {
                    a.properties
                        .insert(String::from("__proto__"), Property::hidden(proto));
                }
                None => {
                    a.properties
                        .insert(String::from("__proto__"), Property::hidden(JsValue::Null));
                }
            }
            JsValue::Bool(true)
        }
        JsValue::Function(func) => {
            func.borrow_mut().object_proto = new_proto;
            JsValue::Bool(true)
        }
        _ => {
            let err = vm.make_type_error("Reflect.setPrototypeOf called on non-object");
            vm.throw_native(err);
            JsValue::Undefined
        }
    }
}

/// `Reflect.isExtensible(target)` — ES2023 §28.1.6.
/// Throws TypeError if target is not an Object (unlike `Object.isExtensible`,
/// which coerces non-objects to `false`).
pub fn reflect_is_extensible(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(v @ (JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))) => {
            native_object::object_is_extensible(vm, core::slice::from_ref(v))
        }
        _ => {
            let err = vm.make_type_error("Reflect.isExtensible called on non-object");
            vm.throw_native(err);
            JsValue::Undefined
        }
    }
}

/// `Reflect.preventExtensions(target)` — ES2023 §28.1.11.
/// Throws TypeError on non-objects; returns `true` on success.
pub fn reflect_prevent_extensions(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(v @ (JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))) => {
            native_object::object_prevent_extensions(vm, core::slice::from_ref(v));
            JsValue::Bool(true)
        }
        _ => {
            let err = vm.make_type_error("Reflect.preventExtensions called on non-object");
            vm.throw_native(err);
            JsValue::Undefined
        }
    }
}

pub fn reflect_define_metadata(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let metadata_key = args
        .first()
        .cloned()
        .unwrap_or(JsValue::Undefined)
        .to_js_string();
    let metadata_value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let target = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    let slot = metadata_slot_name(args, 3);
    if let Some(bucket) = get_metadata_bucket(&target, &slot, true) {
        bucket.set_property(metadata_key, metadata_value);
    }
    JsValue::Undefined
}

pub fn reflect_get_own_metadata(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let metadata_key = args
        .first()
        .cloned()
        .unwrap_or(JsValue::Undefined)
        .to_js_string();
    let target = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let slot = metadata_slot_name(args, 2);
    if let Some(bucket) = get_metadata_bucket(&target, &slot, false) {
        return bucket.get_property(&metadata_key);
    }
    JsValue::Undefined
}

pub fn reflect_get_metadata(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut target = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let metadata_key = args
        .first()
        .cloned()
        .unwrap_or(JsValue::Undefined)
        .to_js_string();
    let slot = metadata_slot_name(args, 2);
    loop {
        if let Some(bucket) = get_metadata_bucket(&target, &slot, false) {
            let value = bucket.get_property(&metadata_key);
            if !value.is_undefined() {
                return value;
            }
        }
        target = target_prototype_value(&target);
        if target.is_null() || target.is_undefined() {
            return JsValue::Undefined;
        }
        let _ = vm;
    }
}

pub fn reflect_metadata(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let metadata_key = args.first().cloned().unwrap_or(JsValue::Undefined);
    let metadata_value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let mut bound_args = Vec::new();
    bound_args.push(metadata_key);
    bound_args.push(metadata_value);
    JsValue::Function(Rc::new(RefCell::new(JsFunction {
        name: Some(String::from("metadata").into()),
        kind: FnKind::Native(reflect_metadata_decorator),
        object_proto: None,
        this_binding: None,
        upvalues: Captures::default(),
        prototype: None,
        own_props: Default::default(),
        arity: Some(2),
        extras: crate::value::FunctionExtras::arguments(bound_args),
    })))
}

fn reflect_metadata_decorator(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.len() < 3 {
        return JsValue::Undefined;
    }
    let metadata_key = args[0].clone();
    let metadata_value = args[1].clone();
    let target = args[2].clone();
    if args.len() >= 4 {
        let property_key = args[3].clone();
        reflect_define_metadata(vm, &[metadata_key, metadata_value, target, property_key])
    } else {
        reflect_define_metadata(vm, &[metadata_key, metadata_value, target])
    }
}

/// Install the Reflect object into globals.
pub fn install_reflect(vm: &mut Vm) {
    let reflect = JsValue::new_object();
    reflect.set_property(String::from("get"), native_fn("get", reflect_get));
    reflect.set_property(String::from("set"), native_fn("set", reflect_set));
    reflect.set_property(String::from("has"), native_fn("has", reflect_has));
    reflect.set_property(
        String::from("deleteProperty"),
        native_fn("deleteProperty", reflect_delete_property),
    );
    reflect.set_property(
        String::from("ownKeys"),
        native_fn("ownKeys", reflect_own_keys),
    );
    reflect.set_property(
        String::from("getOwnPropertyDescriptor"),
        native_fn("getOwnPropertyDescriptor", super::native_object::object_get_own_property_descriptor),
    );
    reflect.set_property(String::from("apply"), native_fn("apply", reflect_apply));
    reflect.set_property(
        String::from("construct"),
        native_fn("construct", reflect_construct),
    );
    reflect.set_property(
        String::from("defineProperty"),
        native_fn("defineProperty", reflect_define_property),
    );
    reflect.set_property(
        String::from("getPrototypeOf"),
        native_fn("getPrototypeOf", reflect_get_prototype_of),
    );
    reflect.set_property(
        String::from("setPrototypeOf"),
        native_fn("setPrototypeOf", reflect_set_prototype_of),
    );
    reflect.set_property(
        String::from("isExtensible"),
        native_fn("isExtensible", reflect_is_extensible),
    );
    reflect.set_property(
        String::from("preventExtensions"),
        native_fn("preventExtensions", reflect_prevent_extensions),
    );
    reflect.set_property(
        String::from("defineMetadata"),
        native_fn("defineMetadata", reflect_define_metadata),
    );
    reflect.set_property(
        String::from("getOwnMetadata"),
        native_fn("getOwnMetadata", reflect_get_own_metadata),
    );
    reflect.set_property(
        String::from("getMetadata"),
        native_fn("getMetadata", reflect_get_metadata),
    );
    reflect.set_property(
        String::from("metadata"),
        native_fn("metadata", reflect_metadata),
    );
    vm.set_global("Reflect", reflect);
}
