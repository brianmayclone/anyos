//! Symbol — ES6+ unique identifiers.
//!
//! Symbols are represented as JsValue::String with a unique
//! prefix `__symbol__<id>__` that makes them distinguishable.
//! Well-known symbols (Symbol.iterator, Symbol.toPrimitive, etc.)
//! are pre-defined with fixed names.

use alloc::format;
use alloc::string::String;

use super::{native_fn, Vm};
use crate::value::*;

// Well-known symbol keys (use __symbol__0_ prefix so is_symbol_value() recognizes them)
pub const WELL_KNOWN_ITERATOR: &str = "__symbol__0_Symbol.iterator";
pub const WELL_KNOWN_ASYNC_ITERATOR: &str = "__symbol__0_Symbol.asyncIterator";
pub const WELL_KNOWN_TO_PRIMITIVE: &str = "__symbol__0_Symbol.toPrimitive";
pub const WELL_KNOWN_TO_STRING_TAG: &str = "__symbol__0_Symbol.toStringTag";
pub const WELL_KNOWN_HAS_INSTANCE: &str = "__symbol__0_Symbol.hasInstance";
pub const WELL_KNOWN_MATCH: &str = "__symbol__0_Symbol.match";
pub const WELL_KNOWN_MATCH_ALL: &str = "__symbol__0_Symbol.matchAll";
pub const WELL_KNOWN_REPLACE: &str = "__symbol__0_Symbol.replace";
pub const WELL_KNOWN_SEARCH: &str = "__symbol__0_Symbol.search";
pub const WELL_KNOWN_SPLIT: &str = "__symbol__0_Symbol.split";
pub const WELL_KNOWN_IS_CONCAT_SPREADABLE: &str = "__symbol__0_Symbol.isConcatSpreadable";
pub const WELL_KNOWN_SPECIES: &str = "__symbol__0_Symbol.species";
pub const WELL_KNOWN_UNSCOPABLES: &str = "__symbol__0_Symbol.unscopables";

// Monotonically increasing symbol counter.
use core::sync::atomic::{AtomicU64, Ordering};
static NEXT_SYMBOL_ID: AtomicU64 = AtomicU64::new(1);

// ═══════════════════════════════════════════════════════════
// Symbol constructor
// ═══════════════════════════════════════════════════════════

/// `Symbol(description)` — creates a unique symbol value.
/// Calling with `new Symbol()` should throw, but we allow it
/// and return a string-based symbol representation.
pub fn ctor_symbol(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let desc = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    let id = NEXT_SYMBOL_ID.fetch_add(1, Ordering::Relaxed);
    JsValue::String(format!("__symbol__{}_{}", id, desc).into())
}

/// `Symbol.prototype.description`.
pub fn symbol_description_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    symbol_raw_value(&vm.current_this)
        .as_deref()
        .map(symbol_description_from_raw)
        .unwrap_or(JsValue::Undefined)
}

/// `Symbol.prototype.toString()`.
pub fn symbol_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    symbol_raw_value(&vm.current_this)
        .as_deref()
        .map(|s| JsValue::String(super::native_string::symbol_display_name(s).into()))
        .unwrap_or(JsValue::Undefined)
}

/// `Symbol.prototype.valueOf()`.
pub fn symbol_value_of(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    symbol_raw_value(&vm.current_this)
        .map(JsValue::string)
        .unwrap_or(JsValue::Undefined)
}

pub(crate) fn symbol_description_from_raw(s: &str) -> JsValue {
    if let Some(rest) = s.strip_prefix("__symbol__") {
        if let Some(idx) = rest.find('_') {
            if idx + 1 == rest.len() {
                return JsValue::Undefined;
            }
            return JsValue::String((String::from(&rest[idx + 1..])).into());
        }
    }
    if let Some(rest) = s.strip_prefix("__symbol_global__") {
        return JsValue::String(String::from(rest).into());
    }
    JsValue::Undefined
}

fn symbol_raw_value(value: &JsValue) -> Option<String> {
    match value {
        JsValue::String(s) if super::is_symbol_value(value) => Some(s.clone().into()),
        JsValue::Object(obj) => {
            let obj = obj.borrow();
            match obj.primitive_value.as_deref() {
                Some(JsValue::String(s)) => {
                    let candidate = JsValue::String(s.clone());
                    super::is_symbol_value(&candidate).then(|| s.clone().into())
                }
                _ => None,
            }
        }
        _ => None,
    }
}

// ═══════════════════════════════════════════════════════════
// Symbol static methods / well-known symbols
// ═══════════════════════════════════════════════════════════

/// `Symbol.for(key)` — returns a globally shared symbol for the key.
/// We implement a simple global registry via a naming convention.
pub fn symbol_for(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let key = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    JsValue::String(format!("__symbol_global__{}", key).into())
}

/// `Symbol.keyFor(sym)` — reverse lookup of Symbol.for.
pub fn symbol_key_for(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(JsValue::String(s)) = args.first() {
        if let Some(rest) = s.strip_prefix("__symbol_global__") {
            return JsValue::String(String::from(rest).into());
        }
    }
    JsValue::Undefined
}

/// Install well-known symbols on the Symbol constructor object.
pub fn install_well_known_symbols(symbol_ctor: &JsValue) {
    symbol_ctor.set_property(
        String::from("iterator"),
        JsValue::String(String::from(WELL_KNOWN_ITERATOR).into()),
    );
    symbol_ctor.set_property(
        String::from("toPrimitive"),
        JsValue::String(String::from(WELL_KNOWN_TO_PRIMITIVE).into()),
    );
    symbol_ctor.set_property(
        String::from("toStringTag"),
        JsValue::String(String::from(WELL_KNOWN_TO_STRING_TAG).into()),
    );
    symbol_ctor.set_property(
        String::from("hasInstance"),
        JsValue::String(String::from(WELL_KNOWN_HAS_INSTANCE).into()),
    );
    symbol_ctor.set_property(
        String::from("isConcatSpreadable"),
        JsValue::String(String::from(WELL_KNOWN_IS_CONCAT_SPREADABLE).into()),
    );
    symbol_ctor.set_property(
        String::from("species"),
        JsValue::String(String::from(WELL_KNOWN_SPECIES).into()),
    );
    symbol_ctor.set_property(
        String::from("match"),
        JsValue::String(String::from(WELL_KNOWN_MATCH).into()),
    );
    symbol_ctor.set_property(
        String::from("matchAll"),
        JsValue::String(String::from(WELL_KNOWN_MATCH_ALL).into()),
    );
    symbol_ctor.set_property(
        String::from("replace"),
        JsValue::String(String::from(WELL_KNOWN_REPLACE).into()),
    );
    symbol_ctor.set_property(
        String::from("search"),
        JsValue::String(String::from(WELL_KNOWN_SEARCH).into()),
    );
    symbol_ctor.set_property(
        String::from("split"),
        JsValue::String(String::from(WELL_KNOWN_SPLIT).into()),
    );
    symbol_ctor.set_property(
        String::from("unscopables"),
        JsValue::String(String::from(WELL_KNOWN_UNSCOPABLES).into()),
    );
    symbol_ctor.set_property(
        String::from("asyncIterator"),
        JsValue::String(String::from("__symbol__0_Symbol.asyncIterator").into()),
    );

    // Static methods
    symbol_ctor.set_property(String::from("for"), native_fn("for", symbol_for));
    symbol_ctor.set_property(String::from("keyFor"), native_fn("keyFor", symbol_key_for));
}
