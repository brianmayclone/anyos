//! `__defineGetter__` and its relatives (ECMAScript B.2.2).

use alloc::string::String;

use super::{native_fn_with_length, native_object, Vm};
use crate::value::JsValue;

/// The functions for `Object.prototype`.
pub(super) fn install(mut add: impl FnMut(String, JsValue)) {
    let functions: [(&str, fn(&mut Vm, &[JsValue]) -> JsValue, usize); 4] = [
        ("__defineGetter__", |vm, args| define(vm, args, "get"), 2),
        ("__defineSetter__", |vm, args| define(vm, args, "set"), 2),
        ("__lookupGetter__", |vm, args| look_up(vm, args, "get"), 1),
        ("__lookupSetter__", |vm, args| look_up(vm, args, "set"), 1),
    ];
    for (name, function, length) in functions {
        add(name.into(), native_fn_with_length(name, function, length));
    }
}

fn define(vm: &mut Vm, args: &[JsValue], kind: &str) -> JsValue {
    let target = vm.current_this.clone();
    let function = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let problem = if target.is_nullish() {
        "Cannot convert undefined or null to object"
    } else if !matches!(function, JsValue::Function(_)) {
        "The accessor is not a function"
    } else {
        ""
    };
    if !problem.is_empty() {
        let error = vm.make_type_error(problem);
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    // A primitive has no properties that anyone could see later.
    if matches!(target, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        let descriptor = JsValue::new_object();
        descriptor.set_property(kind.into(), function);
        descriptor.set_property("enumerable".into(), JsValue::Bool(true));
        descriptor.set_property("configurable".into(), JsValue::Bool(true));
        let key = args.first().cloned().unwrap_or(JsValue::Undefined);
        native_object::object_define_property(vm, &[target, key, descriptor]);
    }
    JsValue::Undefined
}

fn look_up(vm: &mut Vm, args: &[JsValue], kind: &str) -> JsValue {
    let mut object = vm.current_this.clone();
    let key = args.first().cloned().unwrap_or(JsValue::Undefined);
    // The bound also ends the search in a proxy that is its own prototype.
    for _ in 0..1000 {
        let descriptor = native_object::object_get_own_property_descriptor(vm, &[object.clone(), key.clone()]);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if matches!(descriptor, JsValue::Object(_)) {
            return descriptor.get_property(kind);
        }
        object = native_object::object_get_prototype_of(vm, &[object]);
        if vm.pending_exception.is_some() || object.is_nullish() {
            break;
        }
    }
    JsValue::Undefined
}
