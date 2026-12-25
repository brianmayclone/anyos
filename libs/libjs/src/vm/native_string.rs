//! String.prototype methods.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::Vm;
use crate::units;
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Helper: get `this` as a String
// ═══════════════════════════════════════════════════════════

fn is_regexp_like(vm: &mut Vm, search: &JsValue) -> Option<bool> {
    match search {
        JsValue::Object(obj) => {
            let o = obj.borrow();
            if o.internal_tag.as_deref() == Some(super::native_regexp::REGEXP_TAG) {
                return Some(true);
            }
            drop(o);
            match vm.get_property_invoking_getter(search, super::native_symbol::WELL_KNOWN_MATCH) {
                JsValue::Undefined => Some(false),
                JsValue::Bool(b) => Some(b),
                JsValue::Null => Some(false),
                _ if vm.pending_exception.is_some() => None,
                _ => Some(true),
            }
        }
        _ => Some(false),
    }
}

/// Per ECMA: `String.prototype.{split,replace,replaceAll}` must first call
/// GetMethod on the relevant well-known symbol on their first argument.
/// If a callable is returned, dispatch to it; otherwise the caller falls
/// through to the basic string-based implementation. Errors from the getter
/// or the dispatched call are propagated through `pending_exception`.
pub(crate) fn dispatch_string_well_known(
    vm: &mut Vm,
    args: &[JsValue],
    sym_key: &str,
) -> Option<JsValue> {
    let arg = args.first()?;
    if !matches!(arg, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        return None;
    }
    let arg_clone = arg.clone();
    let method = vm.get_property_invoking_getter(&arg_clone, sym_key);
    if vm.pending_exception.is_some() {
        return Some(JsValue::Undefined);
    }
    if !method.is_function() {
        return None;
    }
    let this_str = match this_string_checked(vm) {
        Some(s) => JsValue::String(s.into()),
        None => return Some(JsValue::Undefined),
    };
    // Forward all original args after the search value (e.g. replacement,
    // limit) to the user-defined symbol method, with the search value as
    // `this`.
    let mut call_args: Vec<JsValue> = Vec::with_capacity(args.len());
    call_args.push(this_str);
    for extra in args.iter().skip(1) {
        call_args.push(extra.clone());
    }
    let result = vm.call_value(&method, &call_args, arg_clone);
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return Some(JsValue::Undefined);
    }
    if vm.pending_exception.is_some() {
        return Some(JsValue::Undefined);
    }
    Some(result)
}

fn reject_regexp_search(vm: &mut Vm, args: &[JsValue]) -> bool {
    if let Some(search) = args.first() {
        let Some(is_regexp) = is_regexp_like(vm, search) else {
            return true;
        };
        if is_regexp {
            let err = vm.make_type_error("The method doesn't accept regular expressions");
            vm.throw_native(err);
            return true;
        }
    }
    false
}

fn this_string(vm: &Vm) -> String {
    match &vm.current_this {
        JsValue::String(s) => s.clone().into(),
        JsValue::Object(obj) => {
            let o = obj.borrow();
            match o.primitive_value.as_deref() {
                Some(JsValue::String(s)) => s.clone().into(),
                _ => vm.current_this.to_js_string(),
            }
        }
        _ => vm.current_this.to_js_string(),
    }
}

/// RequireObjectCoercible + ToString. Throws TypeError for null/undefined.
/// For Objects, calls Symbol.toPrimitive if present, otherwise falls back to basic coercion.
/// Returns None if an exception was thrown.
pub fn this_string_checked(vm: &mut Vm) -> Option<JsStr> {
    let this = vm.current_this.clone();
    match &this {
        JsValue::Null | JsValue::Undefined => {
            let err = vm.make_type_error("Cannot convert undefined or null to object");
            vm.throw_native(err);
            None
        }
        JsValue::String(s) => {
            if super::is_symbol_value(&this) {
                let err = vm.make_type_error("Cannot convert a Symbol value to a string");
                vm.throw_native(err);
                None
            } else {
                Some(s.clone())
            }
        }
        JsValue::Number(_) | JsValue::Bool(_) | JsValue::BigInt(_) => Some(this.to_js_string().into()),
        JsValue::Object(obj) => {
            if let Some(prim) = obj.borrow().primitive_value.as_deref() {
                if super::is_symbol_value(prim) {
                    let err = vm.make_type_error("Cannot convert a Symbol value to a string");
                    vm.throw_native(err);
                    return None;
                }
                return Some(prim.to_js_string().into());
            }
            let prim = vm.to_primitive_for_op(this, "string");
            if vm.pending_exception.is_some() {
                return None;
            }
            if super::is_symbol_value(&prim) {
                let err = vm.make_type_error("Cannot convert a Symbol value to a string");
                vm.throw_native(err);
                return None;
            }
            Some(prim.to_js_string().into())
        }
        JsValue::Array(_) | JsValue::Function(_) => {
            let prim = vm.to_primitive_for_op(this, "string");
            if vm.pending_exception.is_some() {
                return None;
            }
            if super::is_symbol_value(&prim) {
                let err = vm.make_type_error("Cannot convert a Symbol value to a string");
                vm.throw_native(err);
                return None;
            }
            Some(prim.to_js_string().into())
        }
        _ => Some(this_string(vm).into()),
    }
}

fn this_string_value(vm: &mut Vm) -> Option<String> {
    let this = vm.current_this.clone();
    match this {
        JsValue::String(s) => Some(s.into()),
        JsValue::Object(obj) => {
            let primitive = {
                let borrowed = obj.borrow();
                borrowed.primitive_value.clone()
            };
            match primitive {
                Some(prim) => match *prim {
                    JsValue::String(s) => Some(s.into()),
                    _ => {
                        let err = vm.make_type_error(
                            "String.prototype method called on incompatible receiver",
                        );
                        vm.throw_native(err);
                        None
                    }
                },
                _ => {
                    let err = vm
                        .make_type_error("String.prototype method called on incompatible receiver");
                    vm.throw_native(err);
                    None
                }
            }
        }
        _ => {
            let err = vm.make_type_error("String.prototype method called on incompatible receiver");
            vm.throw_native(err);
            None
        }
    }
}

pub(crate) fn arg_to_number_checked(vm: &mut Vm, value: &JsValue) -> Option<f64> {
    let n = crate::vm::native_array::to_number_vm(vm, value);
    if vm.pending_exception.is_some() {
        None
    } else {
        Some(n)
    }
}

/// The arguments with those at the given places turned into numbers, or
/// None after an exception.
pub(super) fn numbers<'a>(vm: &mut Vm, args: &'a [JsValue], places: &[usize]) -> Option<alloc::borrow::Cow<'a, [JsValue]>> {
    coerced(args, places, |value| {
        if super::is_symbol_value(value) {
            let error = vm.make_type_error("Cannot convert a Symbol value to a number");
            vm.throw_native(error);
            return None;
        }
        arg_to_number_checked(vm, value).map(JsValue::Number)
    })
}

/// The same for strings.
pub(super) fn strings<'a>(vm: &mut Vm, args: &'a [JsValue], places: &[usize]) -> Option<alloc::borrow::Cow<'a, [JsValue]>> {
    coerced(args, places, |value| arg_to_string_checked(vm, value).map(JsValue::string))
}

// Everything but objects is converted correctly without the engine.
fn coerced<'a>(
    args: &'a [JsValue], places: &[usize], mut convert: impl FnMut(&JsValue) -> Option<JsValue>,
) -> Option<alloc::borrow::Cow<'a, [JsValue]>> {
    let mut args = alloc::borrow::Cow::Borrowed(args);
    for &at in places {
        if args.get(at).is_some_and(|value| {
            matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) || super::is_symbol_value(value)
        }) {
            let value = convert(&args[at])?;
            args.to_mut()[at] = value;
        }
    }
    Some(args)
}

pub(super) fn arg_to_string_checked(vm: &mut Vm, value: &JsValue) -> Option<String> {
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

/// The same without copying what is a string already.
pub(super) fn arg_to_text_checked(vm: &mut Vm, value: &JsValue) -> Option<JsStr> {
    match value {
        JsValue::String(text) if !super::is_symbol_value(value) => Some(text.clone()),
        _ => arg_to_string_checked(vm, value).map(JsStr::from),
    }
}

fn to_integer_or_infinity_for_index(vm: &mut Vm, value: Option<&JsValue>) -> Option<f64> {
    let Some(value) = value else {
        return Some(0.0);
    };
    let n = arg_to_number_checked(vm, value)?;
    if n.is_nan() || n == 0.0 {
        Some(0.0)
    } else if !n.is_finite() {
        Some(n)
    } else {
        Some((n as i64) as f64)
    }
}

fn search_string_arg_or_undefined(vm: &mut Vm, args: &[JsValue]) -> Option<String> {
    match args.first() {
        Some(v) => arg_to_string_checked(vm, v),
        None => Some(String::from("undefined")),
    }
}

/// One storable character per UTF-16 code unit, for indexing.
fn chars_vec(s: &str) -> Vec<char> {
    units::unit_vec(s)
}

/// Resolve a possibly-negative index against a char length.
fn resolve_index(idx: f64, len: usize) -> usize {
    let index = idx as i64;
    if index < 0 {
        len.saturating_sub(index.unsigned_abs() as usize)
    } else {
        (index as usize).min(len)
    }
}

/// Safely convert an f64 to usize, clamping NaN/negative to 0 and Infinity/huge to `cap`.
#[inline]
fn to_usize_clamped(n: f64, cap: usize) -> usize {
    if n.is_nan() || n < 0.0 {
        return 0;
    }
    if !n.is_finite() || n >= cap as f64 {
        return cap;
    }
    n as usize
}

// ═══════════════════════════════════════════════════════════
// String.prototype methods
// ═══════════════════════════════════════════════════════════

pub fn string_char_at(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let Some(idx) = to_integer_or_infinity_for_index(vm, args.first()) else {
        return JsValue::Undefined;
    };
    let unit = if idx < 0.0 || !idx.is_finite() { None } else { s.char_at(idx as usize) };
    JsValue::String(unit.unwrap_or_default().into())
}

/// The code unit of a text as `charCodeAt` returns it. None if the arguments
/// need a conversion.
#[inline]
pub(super) fn code_unit(receiver: &JsValue, index: Option<&JsValue>) -> Option<JsValue> {
    let (JsValue::String(text), Some(&JsValue::Number(index))) = (receiver, index) else { return None };
    if !(0.0..4e9).contains(&index) || super::is_symbol_value(receiver) {
        return None;
    }
    Some(JsValue::Number(text.unit_at(index as usize).map_or(f64::NAN, f64::from)))
}

pub fn string_char_code_at(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(unit) = code_unit(&vm.current_this, args.first()) {
        return unit;
    }
    let Some(text) = this_string_checked(vm) else { return JsValue::Undefined };
    let Some(index) = to_integer_or_infinity_for_index(vm, args.first()) else {
        return JsValue::Undefined;
    };
    if index < 0.0 || !index.is_finite() {
        return JsValue::Number(f64::NAN);
    }
    JsValue::Number(text.unit_at(index as usize).map_or(f64::NAN, f64::from))
}

pub fn string_code_point_at(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let idx = match to_integer_or_infinity_for_index(vm, args.first()) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if idx.is_nan() || idx < 0.0 || !idx.is_finite() {
        return JsValue::Undefined;
    }
    let idx = idx as usize;
    if let Some(first) = s.unit_at(idx) {
        let first = first as u32;
        let second = s.unit_at(idx + 1).unwrap_or(0) as u32;
        JsValue::Number(if (0xD800..0xDC00).contains(&first) && (0xDC00..0xE000).contains(&second) {
            0x1_0000 + ((first - 0xD800) << 10) + (second - 0xDC00)
        } else {
            first
        } as f64)
    } else {
        JsValue::Undefined
    }
}

pub fn string_index_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match search_string_arg_or_undefined(vm, args) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let from = match to_integer_or_infinity_for_index(vm, args.get(1)) {
        Some(n) => to_usize_clamped(n, s.unit_len()),
        None => return JsValue::Undefined,
    };
    JsValue::Number(s.unit_find(&search, from).map_or(-1.0, |at| at as f64))
}

pub fn string_last_index_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match search_string_arg_or_undefined(vm, args) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let s_len = s.unit_len();

    let from = match args.get(1) {
        Some(v) => {
            let n = match arg_to_number_checked(vm, v) {
                Some(n) => n,
                None => return JsValue::Undefined,
            };
            if n.is_nan() {
                s_len
            } else {
                to_usize_clamped((n as i64) as f64, s_len)
            }
        }
        None => s_len,
    };

    JsValue::Number(s.unit_rfind(&search, from).map_or(-1.0, |at| at as f64))
}

pub fn string_includes(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if reject_regexp_search(vm, args) {
        return JsValue::Undefined;
    }
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match search_string_arg_or_undefined(vm, args) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let from = match to_integer_or_infinity_for_index(vm, args.get(1)) {
        Some(n) => to_usize_clamped(n, s.unit_len()),
        None => return JsValue::Undefined,
    };
    JsValue::Bool(s.unit_find(&search, from).is_some())
}

pub fn string_starts_with(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if reject_regexp_search(vm, args) {
        return JsValue::Undefined;
    }
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match search_string_arg_or_undefined(vm, args) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let from = match to_integer_or_infinity_for_index(vm, args.get(1)) {
        Some(n) => to_usize_clamped(n, s.unit_len()),
        None => return JsValue::Undefined,
    };
    JsValue::Bool(s.unit_slice(from, from + units::len(&search)) == search)
}

pub fn string_ends_with(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if reject_regexp_search(vm, args) {
        return JsValue::Undefined;
    }
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match search_string_arg_or_undefined(vm, args) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let (len, search_len) = (s.unit_len(), units::len(&search));

    let end_pos = match args.get(1) {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) if n.is_nan() => len,
            Some(n) => to_usize_clamped((n as i64) as f64, len),
            None => return JsValue::Undefined,
        },
        None => len,
    };

    if search_len > end_pos {
        return JsValue::Bool(false);
    }
    let start = end_pos - search_len;
    JsValue::Bool(s.unit_slice(start, end_pos) == search)
}

/// Part of an ASCII text between two numbers.
pub(crate) fn plain_slice(receiver: &JsValue, args: &[JsValue]) -> Option<JsValue> {
    let JsValue::String(text) = receiver else { return None };
    let number = |at: usize, missing: f64| match args.get(at) {
        None => Some(missing),
        Some(JsValue::Undefined) if at == 1 => Some(missing),
        Some(JsValue::Number(number)) => Some(*number),
        _ => None,
    };
    if super::is_symbol_value(receiver) {
        return None;
    }
    let len = text.unit_len();
    let (start, end) = (resolve_index(number(0, 0.0)?, len), resolve_index(number(1, f64::INFINITY)?, len));
    if len != text.len() {
        return None;
    }
    if start == 0 && end == len {
        return Some(receiver.clone());
    }
    Some(JsValue::String(String::from(if start < end { &text[start..end] } else { "" }).into()))
}

/// An ASCII text in upper or lower case. It often has it already.
pub(crate) fn ascii_case(receiver: &JsValue, upper: bool) -> Option<JsValue> {
    let JsValue::String(text) = receiver else { return None };
    if !text.is_ascii() || super::is_symbol_value(receiver) {
        return None;
    }
    let other = if upper { u8::is_ascii_lowercase } else { u8::is_ascii_uppercase };
    if !text.as_bytes().iter().any(other) {
        return Some(receiver.clone());
    }
    Some(JsValue::String(if upper { text.to_ascii_uppercase() } else { text.to_ascii_lowercase() }.into()))
}

pub fn string_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(part) = plain_slice(&vm.current_this, args) {
        return part;
    }
    let Some(text) = this_string_checked(vm) else { return JsValue::Undefined };
    let start = match args.first() {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => n,
            None => return JsValue::Undefined,
        },
        None => 0.0,
    };
    let end = match args.get(1) {
        None | Some(JsValue::Undefined) => f64::INFINITY,
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => n,
            None => return JsValue::Undefined,
        },
    };
    let len = text.unit_len();
    let start = resolve_index(start, len);
    let end = resolve_index(end, len);
    if start >= end {
        return JsValue::String(String::new().into());
    }
    if len == text.len() {
        return JsValue::String(String::from(&text[start..end]).into());
    }
    JsValue::String(text.unit_slice(start, end).into())
}

pub fn string_substring(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let len = s.unit_len();

    let raw_start = match args.first() {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => n,
            None => return JsValue::Undefined,
        },
        None => 0.0,
    };
    let raw_end = match args.get(1) {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => n,
            None => return JsValue::Undefined,
        },
        None => len as f64,
    };

    let s1 = if raw_start.is_nan() || raw_start < 0.0 {
        0
    } else {
        (raw_start as usize).min(len)
    };
    let s2 = if raw_end.is_nan() || raw_end < 0.0 {
        0
    } else {
        (raw_end as usize).min(len)
    };

    let (start, end) = if s1 <= s2 { (s1, s2) } else { (s2, s1) };
    let result = s.unit_slice(start, end);
    JsValue::String(result.into())
}

pub fn string_substr(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let len = s.unit_len();

    let raw_start = match args.first() {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => n,
            None => return JsValue::Undefined,
        },
        None => 0.0,
    };
    let start = if raw_start.is_nan() {
        0
    } else if raw_start < 0.0 {
        let from_end = len as f64 + raw_start;
        if from_end <= 0.0 {
            0
        } else {
            from_end as usize
        }
    } else {
        (raw_start as usize).min(len)
    };

    let count = match args.get(1) {
        Some(JsValue::Undefined) | None => len.saturating_sub(start),
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) if n.is_nan() || n <= 0.0 => 0,
            Some(n) if !n.is_finite() => len.saturating_sub(start),
            Some(n) => (n as usize).min(len.saturating_sub(start)),
            None => return JsValue::Undefined,
        },
    };
    let end = start.saturating_add(count).min(len);
    let result = s.unit_slice(start, end);
    JsValue::String(result.into())
}

pub fn string_to_lower_case(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(text) = ascii_case(&vm.current_this, false) {
        return text;
    }
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        for lc in c.to_lowercase() {
            out.push(lc);
        }
    }
    JsValue::String(out.into())
}

pub fn string_to_upper_case(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(text) = ascii_case(&vm.current_this, true) {
        return text;
    }
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        for uc in c.to_uppercase() {
            out.push(uc);
        }
    }
    JsValue::String(out.into())
}

pub fn string_trim(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    JsValue::String(String::from(s.trim_matches(crate::regexp::is_whitespace)).into())
}

pub fn string_trim_start(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    JsValue::String(String::from(s.trim_start_matches(crate::regexp::is_whitespace)).into())
}

pub fn string_trim_end(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    JsValue::String(String::from(s.trim_end_matches(crate::regexp::is_whitespace)).into())
}

pub fn string_split(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Per ES §22.1.3.21: GetMethod(separator, @@split) — propagates getter exceptions.
    if let Some(r) = dispatch_string_well_known(vm, args, super::native_symbol::WELL_KNOWN_SPLIT) {
        return r;
    }
    // Check if separator is a RegExp
    if let Some(sep) = args.first() {
        if let JsValue::Object(obj) = sep {
            if obj.borrow().internal_tag.as_deref() == Some(super::native_regexp::REGEXP_TAG) {
                let result = super::native_regexp::string_split_regexp(vm, args);
                if !result.is_undefined() {
                    return result;
                }
            }
        }
    }

    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let sep_val = args.first().cloned();
    let limit = match args.get(1) {
        None | Some(JsValue::Undefined) => usize::MAX,
        Some(v) => {
            // ES §22.1.3.21 step 6: Let lim be ToUint32(limit).
            // Must invoke valueOf()/Symbol.toPrimitive and propagate exceptions.
            let n = match arg_to_number_checked(vm, v) {
                Some(n) => n,
                None => return JsValue::Undefined,
            };
            if n.is_nan() || n < 0.0 {
                0
            } else if !n.is_finite() {
                usize::MAX
            } else {
                n as usize
            }
        }
    };

    // limit === 0 → empty array (ES2023 §22.1.3.21 step 11)
    if limit == 0 {
        return JsValue::new_array(Vec::new());
    }

    let parts: Vec<JsValue> = match &sep_val {
        None | Some(JsValue::Undefined) => {
            vec![JsValue::String(s.into())]
        }
        Some(sep_jv) => {
            let sep_str = match arg_to_string_checked(vm, sep_jv) {
                Some(s) => s,
                None => return JsValue::Undefined,
            };
            if sep_str.is_empty() {
                // Split into individual code units
                chars_vec(&s)
                    .into_iter()
                    .take(limit)
                    .map(|c| {
                        let mut buf = String::new();
                        buf.push(c);
                        JsValue::String(buf.into())
                    })
                    .collect()
            } else {
                let mut result = Vec::new();
                let mut remaining = s.as_str();
                let mut count = 0;
                while count < limit {
                    if let Some(idx) = remaining.find(sep_str.as_str()) {
                        result.push(JsValue::String(String::from(&remaining[..idx]).into()));
                        remaining = &remaining[idx + sep_str.len()..];
                        count += 1;
                    } else {
                        break;
                    }
                }
                if result.len() < limit {
                    result.push(JsValue::String(String::from(remaining).into()));
                }
                result
            }
        }
    };

    JsValue::new_array(parts)
}

/// Append the replacement for `search` found at byte `at`, with its `$` patterns.
fn substitute(out: &mut String, replacement: &str, text: &JsStr, at: usize, search: &str) {
    if !replacement.contains('$') {
        return units::append(out, replacement);
    }
    let start = units::len(&text[..at]);
    let end = start + units::len(search);
    let found = crate::regexp::Match { start, end, groups: vec![Some((start, end))], named_groups: Vec::new() };
    super::native_regexp::apply_replacement(out, replacement, &found, text);
}

pub fn string_replace(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Per ES §22.1.3.17: GetMethod(searchValue, @@replace).
    if let Some(r) = dispatch_string_well_known(vm, args, super::native_symbol::WELL_KNOWN_REPLACE)
    {
        return r;
    }
    // Check if search is a RegExp
    if let Some(search_val) = args.first() {
        if let JsValue::Object(obj) = search_val {
            if obj.borrow().internal_tag.as_deref() == Some(super::native_regexp::REGEXP_TAG) {
                let result = super::native_regexp::string_replace_regexp(vm, args);
                if !result.is_undefined() {
                    return result;
                }
            }
        }
    }

    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match args.first() {
        Some(v) => match arg_to_string_checked(vm, v) {
            Some(s) => s,
            None => return JsValue::Undefined,
        },
        None => String::new(),
    };
    let replace_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let mut replacement = String::new();
    if !replace_arg.is_function() {
        let Some(value) = arg_to_string_checked(vm, &replace_arg) else { return JsValue::Undefined };
        replacement = value;
    }

    // Replace first occurrence only.
    if let Some(idx) = s.find(&search) {
        if replace_arg.is_function() {
            let args = [
                JsValue::String(search.clone().into()),
                JsValue::Number(units::len(&s[..idx]) as f64),
                JsValue::String(s.clone().into()),
            ];
            let result = vm.call_value(&replace_arg, &args, JsValue::Undefined);
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
            }
            if vm.pending_exception.is_some() { return JsValue::Undefined; }
            let Some(value) = arg_to_string_checked(vm, &result) else { return JsValue::Undefined };
            replacement = value;
        }
        let mut result = String::with_capacity(s.len());
        result.push_str(&s[..idx]);
        if replace_arg.is_function() {
            units::append(&mut result, &replacement);
        } else {
            substitute(&mut result, &replacement, &s, idx, &search);
        }
        result.push_str(&s[idx + search.len()..]);
        JsValue::String(result.into())
    } else {
        JsValue::String(s.into())
    }
}

pub fn string_replace_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Per ES §22.1.3.18: GetMethod(searchValue, @@replace).
    if let Some(r) = dispatch_string_well_known(vm, args, super::native_symbol::WELL_KNOWN_REPLACE)
    {
        return r;
    }
    // Check if search is a RegExp (must have global flag)
    if let Some(search_val) = args.first() {
        if let JsValue::Object(obj) = search_val {
            if obj.borrow().internal_tag.as_deref() == Some(super::native_regexp::REGEXP_TAG) {
                let result = super::native_regexp::string_replace_regexp(vm, args);
                if !result.is_undefined() {
                    return result;
                }
            }
        }
    }

    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let search = match args.first() {
        Some(v) => match arg_to_string_checked(vm, v) {
            Some(s) => s,
            None => return JsValue::Undefined,
        },
        None => String::new(),
    };

    // §22.1.3.18 step 5: functionalReplace = IsCallable(replaceValue).
    let replace_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let functional = replace_arg.is_function();
    let static_replacement = if functional {
        String::new()
    } else {
        match arg_to_string_checked(vm, &replace_arg) {
            Some(s) => s,
            None => return JsValue::Undefined,
        }
    };

    // Helper: produce the replacement string for a match at byte index `pos`.
    let make_replacement = |vm: &mut Vm, pos: usize| -> Option<String> {
        if !functional {
            let mut out = String::new();
            substitute(&mut out, &static_replacement, &s, pos, &search);
            return Some(out);
        }
        let call_args = [
            JsValue::String(search.clone().into()),
            JsValue::Number(units::len(&s[..pos]) as f64),
            JsValue::String(s.clone().into()),
        ];
        let result = vm.call_value(&replace_arg, &call_args, JsValue::Undefined);
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return None;
        }
        if vm.pending_exception.is_some() {
            return None;
        }
        arg_to_string_checked(vm, &result)
    };

    if search.is_empty() {
        // Insert replacement between every character (and at start/end).
        let mut result = String::new();
        let first = match make_replacement(vm, 0) {
            Some(r) => r,
            None => return JsValue::Undefined,
        };
        result.push_str(&first);
        let mut byte_pos = 0usize;
        for c in s.chars() {
            byte_pos += c.len_utf8();
            result.push(c);
            let r = match make_replacement(vm, byte_pos) {
                Some(r) => r,
                None => return JsValue::Undefined,
            };
            result.push_str(&r);
        }
        return JsValue::String(result.into());
    }

    let mut result = String::new();
    let mut remaining_offset = 0usize;
    loop {
        let remaining = &s[remaining_offset..];
        if let Some(idx) = remaining.find(search.as_str()) {
            result.push_str(&remaining[..idx]);
            let match_pos = remaining_offset + idx;
            let r = match make_replacement(vm, match_pos) {
                Some(r) => r,
                None => return JsValue::Undefined,
            };
            result.push_str(&r);
            remaining_offset = match_pos + search.len();
        } else {
            result.push_str(remaining);
            break;
        }
    }
    JsValue::String(result.into())
}

pub fn string_repeat(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0]) else { return JsValue::Undefined };
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let n = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    // §22.1.3.16: throw RangeError if count is negative or Infinity
    if n <= -1.0 || n.is_infinite() {
        let err = vm.make_range_error("Invalid count value");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let count = n as usize;
    if s.is_empty() || count == 0 {
        return JsValue::String(String::new().into());
    }
    // Limit allocation to prevent OOM (16 MiB)
    let total = s.len().saturating_mul(count);
    if total > 16 * 1024 * 1024 {
        let err = vm.make_range_error("Invalid count value");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    JsValue::String(s.repeat(count).into())
}

pub fn string_pad_start(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let target_len = match args.first() {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => to_usize_clamped(n, 1 << 20),
            None => return JsValue::Undefined,
        },
        None => 0,
    };
    let pad_str = match args.get(1) {
        Some(v) => match arg_to_string_checked(vm, v) {
            Some(s) => s,
            None => return JsValue::Undefined,
        },
        None => String::from(" "),
    };

    let chars = chars_vec(&s);
    if chars.len() >= target_len || pad_str.is_empty() {
        return JsValue::String(s.into());
    }

    let pad_chars = chars_vec(&pad_str);
    let needed = target_len - chars.len();
    let mut result = String::new();
    let mut i = 0;
    while i < needed {
        units::push(&mut result, pad_chars[i % pad_chars.len()]);
        i += 1;
    }
    result.push_str(&s);
    JsValue::String(result.into())
}

pub fn string_pad_end(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let target_len = match args.first() {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => to_usize_clamped(n, 1 << 20),
            None => return JsValue::Undefined,
        },
        None => 0,
    };
    let pad_str = match args.get(1) {
        Some(v) => match arg_to_string_checked(vm, v) {
            Some(s) => s,
            None => return JsValue::Undefined,
        },
        None => String::from(" "),
    };

    let chars = chars_vec(&s);
    if chars.len() >= target_len || pad_str.is_empty() {
        return JsValue::String(s.into());
    }

    let pad_chars = chars_vec(&pad_str);
    let needed = target_len - chars.len();
    let mut result = String::from(s);
    let mut i = 0;
    while i < needed {
        units::push(&mut result, pad_chars[i % pad_chars.len()]);
        i += 1;
    }
    JsValue::String(result.into())
}

pub fn string_at(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let idx = match args.first() {
        Some(v) => match arg_to_number_checked(vm, v) {
            Some(n) => n as i64,
            None => return JsValue::Undefined,
        },
        None => 0,
    };
    let len = s.unit_len() as i64;
    let actual = if idx < 0 { len + idx } else { idx };
    if actual >= 0 && actual < len {
        s.char_at(actual as usize).map_or(JsValue::Undefined, |unit| JsValue::String(unit.into()))
    } else {
        JsValue::Undefined
    }
}

pub fn string_concat(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut s = match this_string_checked(vm) {
        Some(s) => String::from(s),
        None => return JsValue::Undefined,
    };
    for arg in args {
        let Some(arg_s) = arg_to_string_checked(vm, arg) else {
            return JsValue::Undefined;
        };
        units::append(&mut s, &arg_s);
    }
    JsValue::String(s.into())
}

pub fn string_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let s = match this_string_value(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    JsValue::String(s.into())
}

/// Convert internal symbol representation to "Symbol(description)" display format.
pub(crate) fn symbol_display_name(s: &str) -> String {
    if let Some(rest) = s.strip_prefix("__symbol__") {
        if let Some(idx) = rest.find('_') {
            let desc = &rest[idx + 1..];
            if desc.is_empty() {
                return String::from("Symbol()");
            }
            return alloc::format!("Symbol({})", desc);
        }
    }
    if let Some(rest) = s.strip_prefix("__symbol_global__") {
        return alloc::format!("Symbol({})", rest);
    }
    String::from("Symbol()")
}

/// The name of a property as messages show it: symbols by their description.
pub(crate) fn shown_key(key: &str) -> alloc::borrow::Cow<'_, str> {
    if key.starts_with("__symbol__") || key.starts_with("__symbol_global__") {
        symbol_display_name(key).into()
    } else {
        key.into()
    }
}

// ═══════════════════════════════════════════════════════════
// String static methods
// ═══════════════════════════════════════════════════════════

/// `String.fromCharCode(...codes)` — create string from UTF-16 code units.
pub fn string_from_char_code(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut result = String::new();
    for arg in args {
        let Some(number) = arg_to_number_checked(vm, arg) else { return JsValue::Undefined };
        units::push(&mut result, units::unit_char(super::native_math::to_uint32(number) as u16));
    }
    JsValue::String(result.into())
}

/// `String.fromCodePoint(...codePoints)` — create string from Unicode code points.
pub fn string_from_code_point(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut result = String::new();
    for arg in args {
        let Some(number) = arg_to_number_checked(vm, arg) else { return JsValue::Undefined };
        let valid = (0.0..=0x10_FFFF as f64).contains(&number) && number == (number as u32) as f64;
        if let Some(ch) = units::point_char(number as u32).filter(|_| valid) {
            units::push(&mut result, ch);
        } else {
            let err = vm.make_range_error("Invalid code point");
            vm.throw_native(err);
            return JsValue::Undefined;
        }
    }
    JsValue::String(result.into())
}

/// `String.raw(template, ...substitutions)` — raw template literal tag.
pub fn string_raw(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let template = args.first().cloned().unwrap_or(JsValue::Undefined);
    let raw = if template.is_nullish() { JsValue::Undefined } else { vm.get_for_receiver(&template, "raw", &template) };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if raw.is_nullish() {
        let error = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let count = vm.get_for_receiver(&raw, "length", &raw).to_number();
    let count = if count > 0.0 { count.min(u32::MAX as f64) as usize } else { 0 };
    let mut result = String::new();
    for at in 0..count {
        let part = vm.get_for_receiver(&raw, &alloc::format!("{at}"), &raw);
        let Some(text) = arg_to_string_checked(vm, &part) else { return JsValue::Undefined };
        result.push_str(&text);
        if at + 1 < count {
            if let Some(value) = args.get(at + 1) {
                let Some(text) = arg_to_string_checked(vm, value) else { return JsValue::Undefined };
                result.push_str(&text);
            }
        }
    }
    JsValue::String(result.into())
}

/// `String.prototype.normalize([form])` — ES2023 §22.1.3.14.
///
/// We do not bundle the Unicode normalization tables, so for the four valid
/// `form` values we return the string unchanged (which is correct for any
/// input that contains no characters affected by normalization, i.e. pure
/// ASCII and most precomposed text). Invalid forms throw a `RangeError` per
/// the spec.
pub fn string_normalize(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let form = match args.first() {
        Some(JsValue::Undefined) | None => String::from("NFC"),
        Some(v) => match arg_to_string_checked(vm, v) {
            Some(f) => f,
            None => return JsValue::Undefined,
        },
    };
    if !matches!(form.as_str(), "NFC" | "NFD" | "NFKC" | "NFKD") {
        let err = vm.make_range_error("Invalid normalization form");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    JsValue::String(s.into())
}

/// `String.prototype.localeCompare(that [, locales [, options]])` — ES2023 §22.1.3.10.
///
/// Uses UCA Level-1 (primary-weight) comparison via [`super::uca`]. The
/// embedded Latin/Latin-1/Latin Extended-A table makes western text sort
/// correctly even without an installed Unicode data file; if
/// `/System/share/collation/uca.bin` is present at runtime the full BMP is
/// covered. Accents and case decide between otherwise equal strings. The
/// options `sensitivity` and `numeric` apply; there are no locale tailorings.
pub fn string_locale_compare(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = match this_string_checked(vm) {
        Some(s) => s,
        None => return JsValue::Undefined,
    };
    let that = match args.first() {
        Some(v) => match arg_to_string_checked(vm, v) {
            Some(s) => s,
            None => return JsValue::Undefined,
        },
        None => String::from("undefined"),
    };
    let options = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    let sensitivity = options.get_property("sensitivity").to_js_string();
    let strength = super::uca::Strength {
        accents: !matches!(sensitivity.as_str(), "base" | "case"),
        case: !matches!(sensitivity.as_str(), "base" | "accent"),
        numeric: options.get_property("numeric").to_boolean(),
    };
    let cmp = super::uca::compare(&s, &that, strength);
    JsValue::Number(match cmp {
        core::cmp::Ordering::Less => -1.0,
        core::cmp::Ordering::Equal => 0.0,
        core::cmp::Ordering::Greater => 1.0,
    })
}

/// CreateHTML of ECMAScript B.2.2.2: `(method, tag, attribute)`.
pub(super) const HTML_METHODS: [(&str, &str, &str); 13] = [
    ("anchor", "a", "name"), ("big", "big", ""), ("blink", "blink", ""), ("bold", "b", ""),
    ("fixed", "tt", ""), ("fontcolor", "font", "color"), ("fontsize", "font", "size"),
    ("italics", "i", ""), ("link", "a", "href"), ("small", "small", ""), ("strike", "strike", ""),
    ("sub", "sub", ""), ("sup", "sup", ""),
];

pub(super) fn html_method<const N: usize>(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (_, tag, attribute) = HTML_METHODS[N];
    let Some(text) = this_string_checked(vm) else { return JsValue::Undefined };
    let mut html = alloc::format!("<{tag}");
    if !attribute.is_empty() {
        let Some(value) = arg_to_text_checked(vm, args.first().unwrap_or(&JsValue::Undefined)) else {
            return JsValue::Undefined;
        };
        html.push_str(&alloc::format!(" {attribute}=\"{}\"", value.replace('"', "&quot;")));
    }
    html.push_str(&alloc::format!(">{}</{tag}>", &*text));
    JsValue::String(html.into())
}
