// SPDX-License-Identifier: MIT
//! Built-in functions that only look at their arguments.
//!
//! Scripts ask `Array.isArray` or `Object.is` all the time. Such an answer
//! runs no script and throws nothing, so machine code gets it without leaving
//! the frame. None leaves the call to the function itself. Appending to a plain
//! array is as harmless.

use super::{native_array, native_globals, native_math, native_object, native_string, Vm};
use crate::value::{FnKind, JsValue};

type NativeFn = fn(&mut Vm, &[JsValue]) -> JsValue;

pub(crate) fn answer(vm: &Vm, callee: &JsValue, receiver: &JsValue, args: &[JsValue]) -> Option<JsValue> {
    use JsValue::{Array, Bool, Function, Number, Object};
    let Function(function) = callee else { return None };
    let function = function.borrow();
    let FnKind::Native(native) = function.kind else { return None };
    if !function.bound_args.is_empty() || function.this_binding.is_some() || !function.params.is_empty() {
        return None;
    }
    let is = |other: NativeFn| core::ptr::fn_addr_eq(native, other);
    if is(native_string::string_char_code_at) {
        native_string::code_unit(receiver, args.first())
    } else if is(native_object::object_has_own_property) {
        native_object::has_own_name(receiver, args.first())
    } else if is(native_object::object_is) {
        let [first, second, ..] = args else { return None };
        Some(Bool(native_object::same_value(first, second)))
    } else if is(native_array::array_is_array) {
        match args.first()? {
            // Lists of the host look like arrays, but have a prototype.
            Array(array) => array.borrow().prototype.is_none().then_some(Bool(true)),
            Object(object) => object.borrow().internal_tag.is_none().then_some(Bool(false)),
            _ => Some(Bool(false)),
        }
    } else if is(native_function_call()) {
        // `hasOwnProperty.call(object, name)` and the like.
        match args.split_first() {
            Some((this, rest)) if !is_call(receiver) => answer(vm, receiver, this, rest),
            _ => None,
        }
    } else if is(native_array::array_push) {
        let Array(array) = receiver else { return None };
        let mut array = array.try_borrow_mut().ok()?;
        if !vm.plain_array(&array) || array.len().checked_add(args.len())? > u32::MAX as usize {
            return None;
        }
        for value in args {
            array.push(value.clone());
        }
        Some(Number(array.len() as f64))
    } else if is(native_string::string_slice) {
        native_string::plain_slice(receiver, args)
    } else if is(native_string::string_to_lower_case) {
        native_string::ascii_case(receiver, false)
    } else if is(native_string::string_to_upper_case) {
        native_string::ascii_case(receiver, true)
    } else if is(native_math::math_max) {
        native_math::largest(args).map(Number)
    } else if is(native_math::math_min) {
        native_math::smallest(args).map(Number)
    } else {
        let &Number(number) = args.first()? else { return None };
        if is(native_math::math_floor) {
            Some(Number(native_math::floor_f64(number)))
        } else if is(native_math::math_abs) {
            Some(Number(number.abs()))
        } else if is(native_globals::global_is_nan) {
            Some(Bool(number.is_nan()))
        } else if is(native_globals::global_is_finite) {
            Some(Bool(number.is_finite()))
        } else {
            None
        }
    }
}

fn native_function_call() -> NativeFn {
    super::native_function::function_call
}

/// Whether this is `Function.prototype.call`.
pub(crate) fn is_call(value: &JsValue) -> bool {
    let JsValue::Function(function) = value else { return false };
    let function = function.borrow();
    matches!(function.kind, FnKind::Native(native) if core::ptr::fn_addr_eq(native, native_function_call()))
        && function.bound_args.is_empty() && function.this_binding.is_none()
}

/// Whether `f.call(…)` is the same as calling this `f` as a method.
pub(crate) fn is_plain_script(value: &JsValue) -> bool {
    let JsValue::Function(function) = value else { return false };
    matches!(&function.borrow().kind, FnKind::Bytecode(chunk)
        if !chunk.is_generator && !chunk.is_async && !chunk.is_class_constructor && chunk.pending.is_none())
}
