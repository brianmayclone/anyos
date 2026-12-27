//! Object.prototype methods and Object static methods.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::Vm;
use crate::value::*;

const HIDDEN_PROTO_OVERRIDE: &str = "__proto__";
const HIDDEN_NULL_PROTO: &str = "__null_proto__";

fn object_prototype_value(vm: &Vm, obj: &JsObject) -> JsValue {
    if let Some(prop) = obj.properties.get(HIDDEN_PROTO_OVERRIDE) {
        return prop.value.clone();
    }
    if let Some(proto) = &obj.prototype {
        return JsValue::Object(proto.clone());
    }
    if matches!(
        obj.properties.get(HIDDEN_NULL_PROTO).map(|p| &p.value),
        Some(JsValue::Bool(true))
    ) {
        return JsValue::Null;
    }
    JsValue::Object(vm.object_proto.clone())
}

/// The array or function that ends the chain of ordinary objects.
pub(super) fn foreign_prototype(vm: &Vm, value: &JsValue) -> Option<JsValue> {
    if !vm.foreign_prototypes {
        return None;
    }
    let JsValue::Object(object) = value else { return None };
    let mut link = object.clone();
    loop {
        let next = {
            let object = link.borrow();
            if let Some(proto) = object.properties.get(HIDDEN_PROTO_OVERRIDE) {
                return Some(proto.value.clone()).filter(|value| matches!(value, JsValue::Array(_) | JsValue::Function(_)));
            }
            object.prototype.clone()?
        };
        link = next;
    }
}

fn string_exotic_own_property_descriptor(s: &str, key: &str) -> Option<Property> {
    if key == "length" {
        return Some(Property {
            order: 0,
            value: JsValue::Number(s.chars().count() as f64),
            writable: false,
            enumerable: false,
            configurable: false,
            accessors: None,
        });
    }
    if let Some(idx) = super::try_parse_index(key) {
        if let Some(ch) = s.chars().nth(idx) {
            let mut buf = String::new();
            buf.push(ch);
            return Some(Property {
                order: 0,
                value: JsValue::String(buf.into()),
                writable: false,
                enumerable: true,
                configurable: false,
                accessors: None,
            });
        }
    }
    None
}

fn boxed_string_value(obj: &JsObject) -> Option<String> {
    match obj.primitive_value.as_deref() {
        Some(JsValue::String(s)) => Some(s.clone().into()),
        _ => None,
    }
}

fn function_desc_flag_key(key: &str, flag: &str) -> String {
    alloc::format!("__desc_{}_{}", flag, key)
}

fn function_deleted_builtin_key(key: &str) -> String {
    alloc::format!("__deleted_builtin_{}", key)
}

fn function_builtin_deleted(func: &JsFunction, key: &str) -> bool {
    matches!(
        func.own_props.get(&function_deleted_builtin_key(key)),
        Some(JsValue::Bool(true))
    )
}

fn is_function_hidden_prop_key(key: &str) -> bool {
    key.starts_with("__get_")
        || key.starts_with("__set_")
        || key.starts_with("__desc_")
        || key.starts_with("__deleted_builtin_")
        || key == "__constructable__"
}

pub(super) fn function_has_own(func: &JsFunction, key: &str) -> bool {
    if is_function_hidden_prop_key(key) {
        return false;
    }
    if func.own_props.contains_key(key)
        || func.own_props.contains_key(&alloc::format!("__get_{key}"))
        || func.own_props.contains_key(&alloc::format!("__set_{key}"))
    {
        return true;
    }
    let builtin = match key {
        "name" | "length" => true,
        "prototype" => match &func.kind {
            FnKind::Bytecode(chunk) => chunk.is_constructable() || chunk.is_generator,
            FnKind::Native(_) => matches!(
                func.own_props.get("__constructable__"), Some(JsValue::Bool(true))
            ),
        },
        _ => false,
    };
    builtin && !function_builtin_deleted(func, key)
}

fn function_public_own_prop_names(func: &JsFunction) -> Vec<JsStr> {
    let mut keys: Vec<JsStr> = func
        .own_props
        .keys()
        .filter(|k| !is_function_hidden_prop_key(k))
        .cloned()
        .collect();
    for raw in func.own_props.keys() {
        if let Some(name) = raw
            .strip_prefix("__get_")
            .or_else(|| raw.strip_prefix("__set_"))
        {
            if !keys.iter().any(|k| k == name) {
                keys.push(String::from(name).into());
            }
        }
    }
    keys.retain(|key| !key.starts_with("__symbol_"));
    keys
}

fn function_descriptor_flag(func: &JsFunction, key: &str, flag: &str, default: bool) -> bool {
    // The `prototype` of a constructor is neither listed nor removable, and
    // that of a built-in one cannot be replaced either.
    let default = match (key, &func.kind) {
        ("prototype", FnKind::Native(_)) => false,
        ("prototype", FnKind::Bytecode(chunk)) if chunk.is_constructable() || chunk.is_generator => flag == "writable",
        _ => default,
    };
    match func.own_props.get(&function_desc_flag_key(key, flag)) {
        Some(JsValue::Bool(v)) => *v,
        _ => default,
    }
}

fn existing_property_for_define(target: &JsValue, key: &str) -> Option<Property> {
    match target {
        JsValue::Object(obj) => obj.borrow().get_property_descriptor(key).cloned(),
        JsValue::Array(arr) => {
            let arr = arr.borrow();
            if key == "length" {
                return Some(Property {
                    order: 0,
                    value: JsValue::Number(arr.length as f64),
                    writable: true,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                });
            }
            if let Ok(idx) = key.parse::<usize>() {
                if let Some(prop) = arr.properties.get(key) {
                    return Some(prop.clone());
                }
                if let Some(value) = arr.elements.get(&idx) {
                    return Some(Property {
                        order: 0,
                        value: value.clone(),
                        writable: true,
                        enumerable: true,
                        configurable: true,
                        accessors: None,
                    });
                }
            }
            arr.properties.get(key).cloned()
        }
        JsValue::Function(fn_rc) => {
            let func = fn_rc.borrow();
            let getter = func.own_props.get(&alloc::format!("__get_{key}")).cloned();
            let setter = func.own_props.get(&alloc::format!("__set_{key}")).cloned();
            if getter.is_some() || setter.is_some() {
                // Class bodies store static accessors without flags; those
                // are not enumerable but configurable.
                let mut property = Property::accessor(getter, setter);
                property.enumerable = function_descriptor_flag(&func, key, "enumerable", false);
                property.configurable = function_descriptor_flag(&func, key, "configurable", true);
                return Some(property);
            }
            if let Some(val) = func.own_props.get(key) {
                return Some(Property {
                    order: 0,
                    value: val.clone(),
                    writable: function_descriptor_flag(&func, key, "writable", true),
                    enumerable: function_descriptor_flag(&func, key, "enumerable", true),
                    configurable: function_descriptor_flag(&func, key, "configurable", true),
                    accessors: None,
                });
            }
            match key {
                "name" if !function_builtin_deleted(&func, "name") => Some(Property {
                    order: 0,
                    value: func
                        .name
                        .as_ref()
                        .map(|n| JsValue::String(n.clone().into()))
                        .unwrap_or(JsValue::String(String::new().into())),
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessors: None,
                }),
                "length" if !function_builtin_deleted(&func, "length") => Some(Property {
                    order: 0,
                    value: JsValue::Number(func.arity.map_or(func.params.len(), |n| n as usize) as f64),
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessors: None,
                }),
                "prototype"
                    if !func.kind.is_arrow() && !function_builtin_deleted(&func, "prototype") =>
                {
                    func.prototype.as_ref().map(|proto| Property {
                        order: 0,
                        value: JsValue::Object(proto.clone()),
                        writable: true,
                        enumerable: false,
                        configurable: false,
                        accessors: None,
                    })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn to_property_key(vm: &mut Vm, val: &JsValue) -> Option<String> {
    let key_val = match val {
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
            vm.to_primitive_for_op(val.clone(), "string")
        }
        _ => val.clone(),
    };
    if vm.pending_exception.is_some() {
        return None;
    }
    Some(match key_val {
        JsValue::String(s) => s.into(),
        other => other.to_js_string(),
    })
}

// ═══════════════════════════════════════════════════════════
// Object.prototype methods
// ═══════════════════════════════════════════════════════════

/// Whether an ordinary object has a property with this name.
pub(super) fn has_own_name(receiver: &JsValue, name: Option<&JsValue>) -> Option<JsValue> {
    let (Some(JsValue::String(key)), JsValue::Object(object)) = (name, receiver) else { return None };
    let object = object.borrow();
    (object.internal_tag.is_none() && object.view.is_none() && object.primitive_value.is_none())
        .then(|| JsValue::Bool(object.properties.get_key(key).is_some()))
}

pub fn object_has_own_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // The usual question needs neither a copy of the name nor its hash.
    if let Some(known) = has_own_name(&vm.current_this, args.first()) {
        return known;
    }
    let key = match args.first() {
        Some(v) => match to_property_key(vm, v) {
            Some(k) => k,
            None => return JsValue::Undefined,
        },
        None => String::new(),
    };
    if matches!(vm.current_this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    match &vm.current_this {
        value if super::native_proxy::is_proxy(value) => {
            let proxy = value.clone();
            JsValue::Bool(!super::native_proxy::proxy_descriptor(vm, &proxy, &key).is_undefined())
        }
        JsValue::Object(obj) => {
            let o = obj.borrow();
            if o.has_own(&key) {
                JsValue::Bool(true)
            } else if let Some(s) = boxed_string_value(&o) {
                JsValue::Bool(string_exotic_own_property_descriptor(&s, &key).is_some())
            } else {
                JsValue::Bool(false)
            }
        }
        JsValue::Array(arr) => {
            let a = arr.borrow();
            if let Some(idx) = super::try_parse_index(&key) {
                JsValue::Bool(a.has(idx))
            } else {
                JsValue::Bool(key == "length" || a.properties.contains_key(&key))
            }
        }
        JsValue::String(s) => {
            JsValue::Bool(string_exotic_own_property_descriptor(s, &key).is_some())
        }
        // Function values: check own_props AND built-in properties (name, length, prototype).
        JsValue::Function(f) => JsValue::Bool(function_has_own(&f.borrow(), &key)),
        _ => JsValue::Bool(false),
    }
}

/// `Object.prototype.isPrototypeOf(V)` — returns true if `this` appears anywhere
/// in the prototype chain of `V`.
pub fn object_is_prototype_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // `this` is the candidate prototype; arg[0] is the object whose chain we walk.
    let candidate = vm.current_this.clone();
    if matches!(candidate, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let is_object = |value: &JsValue| matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_));
    let mut link = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !is_object(&candidate) || !is_object(&link) {
        return JsValue::Bool(false);
    }
    loop {
        link = object_get_prototype_of(vm, &[link]);
        if vm.pending_exception.is_some() || !is_object(&link) {
            return JsValue::Bool(false);
        }
        if link.strict_eq(&candidate) {
            return JsValue::Bool(true);
        }
    }
}

fn inherits(object: &JsObject, base: &Rc<RefCell<JsObject>>) -> bool {
    let mut link = object.prototype.clone();
    while let Some(proto) = link {
        if Rc::ptr_eq(&proto, base) {
            return true;
        }
        link = proto.borrow().prototype.clone();
    }
    false
}

pub fn object_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    // §20.1.3.6 step 1–2: Null/Undefined receivers have fixed strings.
    let this = vm.current_this.clone();
    if matches!(this, JsValue::Null) {
        return JsValue::String(String::from("[object Null]").into());
    }
    if matches!(this, JsValue::Undefined) {
        return JsValue::String(String::from("[object Undefined]").into());
    }
    // Determine the builtin tag (step 4–14) before consulting @@toStringTag,
    // so that an accessor on @@toStringTag still overrides it (step 16–17).
    let builtin_tag = match &this {
        JsValue::String(_) if super::is_symbol_value(&this) => "Symbol",
        JsValue::String(_) => "String",
        JsValue::Number(_) => "Number",
        JsValue::BigInt(_) => "BigInt",
        JsValue::Bool(_) => "Boolean",
        JsValue::Array(_) => "Array",
        JsValue::Function(_) => "Function",
        proxy if super::native_proxy::is_proxy(proxy) => {
            let mut target = this.clone();
            while let Some(inner) = super::native_proxy::proxy_target(&target) {
                target = inner;
            }
            match target {
                JsValue::Array(_) => "Array",
                JsValue::Function(_) => "Function",
                _ => "Object",
            }
        }
        JsValue::Object(obj) => {
            let o = obj.borrow();
            match o.internal_tag.as_deref() {
                Some("__boolean__") => "Boolean",
                Some("__number__") => "Number",
                Some("__string__") => "String",
                Some("__symbol__") => "Symbol",
                Some("__regexp__") => "RegExp",
                Some("__date__") => "Date",
                Some("__math__") => "Math",
                Some("__json__") => "JSON",
                Some("__error__") => "Error",
                Some("__arguments__") => "Arguments",
                None if o.properties.contains_key("stack") && inherits(&o, &vm.error_proto) => "Error",
                Some(super::native_typed_array::TYPED_ARRAY_TAG) => {
                    super::native_typed_array::get_typed_array_info(&this)
                        .map_or("Object", |(_, _, _, kind)| kind.name())
                }
                Some(super::native_typed_array::ARRAYBUFFER_TAG) => "ArrayBuffer",
                Some(super::native_typed_array::DATAVIEW_TAG) => "DataView",
                _ => "Object",
            }
        }
        _ => "Object",
    };

    // §20.1.3.6 step 16: Let tag be Get(O, @@toStringTag). Must invoke
    // accessors and propagate any abrupt completion.
    let tag_value =
        vm.get_property_invoking_getter(&this, super::native_symbol::WELL_KNOWN_TO_STRING_TAG);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let kind = if let JsValue::String(tag) = tag_value {
        tag
    } else {
        String::from(builtin_tag).into()
    };
    JsValue::String(alloc::format!("[object {}]", kind).into())
}

pub fn object_value_of(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    vm.current_this.clone()
}

/// `Object.prototype.propertyIsEnumerable(key)`
pub fn object_property_is_enumerable(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let key = match args.first() {
        Some(v) => match to_property_key(vm, v) {
            Some(k) => k,
            None => return JsValue::Undefined,
        },
        None => String::new(),
    };
    if matches!(vm.current_this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    if super::native_proxy::is_proxy(&vm.current_this) {
        let proxy = vm.current_this.clone();
        let descriptor = super::native_proxy::proxy_descriptor(vm, &proxy, &key);
        return JsValue::Bool(descriptor.get_property("enumerable").to_boolean());
    }
    match &vm.current_this {
        JsValue::Object(obj) => {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(&key) {
                JsValue::Bool(prop.enumerable)
            } else if let Some(s) = boxed_string_value(&o) {
                if let Some(prop) = string_exotic_own_property_descriptor(&s, &key) {
                    JsValue::Bool(prop.enumerable)
                } else {
                    JsValue::Bool(false)
                }
            } else {
                JsValue::Bool(false)
            }
        }
        JsValue::Array(arr) => {
            let a = arr.borrow();
            if let Ok(idx) = key.parse::<usize>() {
                JsValue::Bool(a.elements.contains_key(&idx))
            } else if key == "length" {
                JsValue::Bool(false) // length is not enumerable
            } else if let Some(prop) = a.properties.get(&key) {
                JsValue::Bool(prop.enumerable)
            } else {
                JsValue::Bool(false)
            }
        }
        JsValue::String(s) => {
            if let Some(prop) = string_exotic_own_property_descriptor(s, &key) {
                JsValue::Bool(prop.enumerable)
            } else {
                JsValue::Bool(false)
            }
        }
        _ => JsValue::Bool(false),
    }
}

pub fn object_to_locale_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if matches!(vm.current_this, JsValue::Null | JsValue::Undefined) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let to_string = vm.get_property_with_proto(&vm.current_this.clone(), "toString");
    if !to_string.is_function() {
        let err = vm.make_type_error("toString is not callable");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let result = vm.call_value(&to_string, &[], vm.current_this.clone());
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return JsValue::Undefined;
    }
    result
}

// ═══════════════════════════════════════════════════════════
// Object static methods (Object.keys, Object.values, etc.)
// ═══════════════════════════════════════════════════════════

/// The own enumerable string keys, on request followed by the symbols, in
/// the order of EnumerableOwnProperties and CopyDataProperties.
pub(super) fn enumerable_own(vm: &mut Vm, source: &JsValue, symbols: bool) -> Vec<JsStr> {
    match source {
        proxy if super::native_proxy::is_proxy(proxy) => {
            let mut keys = Vec::new();
            for key in super::native_proxy::proxy_own_keys(vm, proxy).unwrap_or_default() {
                if !symbols && key.starts_with("__symbol_") {
                    continue;
                }
                let descriptor = super::native_proxy::proxy_descriptor(vm, proxy, &key);
                if vm.pending_exception.is_some() {
                    return Vec::new();
                }
                if descriptor.get_property("enumerable").to_boolean() {
                    keys.push(key);
                }
            }
            keys
        }
        JsValue::Object(object) => {
            let object = object.borrow();
            let mut keys: Vec<JsStr> = Vec::new();
            if let Some(text) = boxed_string_value(&object) {
                keys.extend((0..crate::units::len(&text)).map(|i| JsStr::from(format_usize(i))));
            }
            keys.extend(object.keys());
            if symbols {
                keys.extend(object.own_symbol_keys().into_iter()
                    .filter(|key| object.properties.get(key).is_some_and(|p| p.enumerable)));
            }
            keys
        }
        JsValue::Array(array) => {
            let array = array.borrow();
            let mut keys: Vec<JsStr> = array.elements.keys().map(|&i| format_usize(i).into()).collect();
            if !array.properties.is_empty() {
                let named = |symbol: bool| array.properties.iter()
                    .filter(move |(key, p)| p.enumerable && key.starts_with("__symbol_") == symbol)
                    .filter(|(key, _)| key.parse::<usize>().map_or(true, |i| !array.has(i)))
                    .map(|(key, _)| key.clone());
                keys.extend(named(false));
                if symbols {
                    keys.extend(named(true));
                }
            }
            keys
        }
        JsValue::Function(function) => {
            let function = function.borrow();
            let mut keys = function_public_own_prop_names(&function);
            if symbols {
                keys.extend(function.own_props.keys().filter(|key| key.starts_with("__symbol_")).cloned());
            }
            keys.retain(|key| function_descriptor_flag(&function, key, "enumerable", true));
            keys
        }
        JsValue::String(text) if !super::is_symbol_value(source) => {
            (0..text.unit_len()).map(|i| format_usize(i).into()).collect()
        }
        _ => Vec::new(),
    }
}

pub fn object_keys(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let keys = enumerable_own(vm, &source, false);
    JsValue::new_array(keys.into_iter().map(JsValue::String).collect())
}

pub fn object_values(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let mut values = Vec::new();
    for key in enumerable_own(vm, &source, false) {
        values.push(vm.get_property_invoking_getter(&source, &key));
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
    }
    JsValue::new_array(values)
}

pub fn object_entries(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let mut entries = Vec::new();
    for key in enumerable_own(vm, &source, false) {
        let value = vm.get_property_invoking_getter(&source, &key);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        entries.push(JsValue::new_array(alloc::vec![JsValue::String(key), value]));
    }
    JsValue::new_array(entries)
}


/// Copy the properties of a record as long as that runs no code. Tells how
/// many are done, or None if it was all of them.
fn assign_record(target: &Rc<RefCell<JsObject>>, source: &Rc<RefCell<JsObject>>) -> Option<usize> {
    if Rc::ptr_eq(target, source) {
        return Some(0);
    }
    let source = source.borrow();
    if !source.is_record() {
        return Some(0);
    }
    let own = source.properties.iter().filter(|(_, property)| property.enumerable);
    for (done, (key, property)) in own.enumerate() {
        if !super::fusion::store_computed(target, key, &mut property.value.clone()) {
            return Some(done);
        }
    }
    None
}

pub fn object_assign(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    if target.is_nullish() {
        vm.throw_native(vm.make_type_error("Cannot convert undefined or null to object"));
        return JsValue::Undefined;
    }
    for source in args.iter().skip(1) {
        let first = match (&target, source) {
            (JsValue::Object(target), JsValue::Object(source)) => assign_record(target, source),
            _ => Some(0),
        };
        let Some(first) = first else { continue };
        for key in enumerable_own(vm, source, true).into_iter().skip(first) {
            let mut value = vm.get_property_invoking_getter(source, &key);
            if let (JsValue::Object(object), None) = (&target, &vm.pending_exception) {
                if super::fusion::store_computed(object, &key, &mut value) {
                    continue;
                }
            }
            if vm.pending_exception.is_some() || !vm.set_property_or_throw(&target, &key, value) {
                return JsValue::Undefined;
            }
        }
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
    }
    target
}

pub fn object_freeze(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().and_then(|value| super::native_proxy::proxy_integrity(vm, value, "preventExtensions")) {
        Some(Err(target)) => {
            object_freeze(vm, &[target]);
            return args[0].clone();
        }
        Some(Ok(done)) => {
            if !done && vm.pending_exception.is_none() {
                let error = vm.make_type_error("'preventExtensions' on proxy: trap returned falsish");
                vm.throw_native(error);
            }
            return args[0].clone();
        }
        None => {}
    }
    freeze_value(args.first());
    args.first().cloned().unwrap_or(JsValue::Undefined)
}

pub(crate) fn freeze_value(value: Option<&JsValue>) {
    match value {
        Some(JsValue::Object(obj)) => {
            let mut o = obj.borrow_mut();
            let keys: Vec<JsStr> = o.properties.keys().cloned().collect();
            for key in keys {
                if let Some(prop) = o.properties.get_mut(&key) {
                    if !prop.is_accessor() {
                        prop.writable = false;
                    }
                    prop.configurable = false;
                }
            }
            // Mark as non-extensible (frozen implies sealed implies non-extensible).
            o.properties.insert(
                String::from("__non_extensible__"),
                crate::value::Property {
                    order: 0,
                    value: JsValue::Bool(true),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                },
            );
        }
        Some(JsValue::Array(arr)) => {
            let mut a = arr.borrow_mut();
            let element_keys: Vec<usize> = a.elements.keys().copied().collect();
            for idx in element_keys {
                let key = format_usize(idx);
                let value = a.elements.get(&idx).cloned().unwrap_or(JsValue::Undefined);
                let prop = a
                    .properties
                    .get_or_insert_with(key, || Property::data(value));
                prop.writable = false;
                prop.configurable = false;
            }
            let current_len = a.length;
            let len_prop = a
                .properties
                .get_or_insert_with(String::from("length"), || Property {
                    order: 0,
                    value: JsValue::Number(current_len as f64),
                    writable: true,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                });
            len_prop.value = JsValue::Number(current_len as f64);
            len_prop.writable = false;
            len_prop.configurable = false;
            a.properties.insert(
                String::from("__non_extensible__"),
                crate::value::Property {
                    order: 0,
                    value: JsValue::Bool(true),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                },
            );
        }
        _ => {}
    }
}

pub fn object_create(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let proto = args.first().cloned().unwrap_or(JsValue::Undefined);
    let mut o = JsObject::new();
    match proto {
        JsValue::Object(obj) => o.prototype = Some(obj),
        JsValue::Array(_) | JsValue::Function(_) => {
            vm.foreign_prototypes = true;
            o.properties.insert(String::from(HIDDEN_PROTO_OVERRIDE), Property::hidden(proto));
        }
        JsValue::Null => {
            o.properties.insert(
                String::from(HIDDEN_NULL_PROTO),
                Property::hidden(JsValue::Bool(true)),
            );
        }
        _ => {}
    }
    let obj = JsValue::Object(Rc::new(RefCell::new(o)));
    if let Some(properties) = args.get(1) {
        if !properties.is_undefined() {
            object_define_properties(vm, &[obj.clone(), properties.clone()]);
        }
    }
    obj
}

pub fn object_define_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !matches!(target, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        let error = vm.make_type_error("Object.defineProperty called on non-object");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    match define_own_property(vm, args) {
        Some(Ok(())) => target,
        Some(Err(message)) => {
            let error = vm.make_type_error(&message);
            vm.throw_native(error);
            JsValue::Undefined
        }
        None => JsValue::Undefined,
    }
}

/// A field of a property descriptor, own or inherited.
fn descriptor_field(vm: &mut Vm, descriptor: &JsValue, name: &str) -> Option<JsValue> {
    let mut at = match descriptor {
        JsValue::Object(object) => Some(object.clone()),
        _ => None,
    };
    while let Some(object) = at {
        let object = object.borrow();
        if let Some(property) = object.properties.get(name) {
            if !property.is_accessor() {
                return Some(property.value.clone());
            }
            drop(object);
            return Some(vm.get_property_invoking_getter(descriptor, name));
        }
        at = object.prototype.clone();
    }
    None
}

/// ECMAScript ValidateAndApplyPropertyDescriptor. `Err` tells why the object
/// refuses the change, `None` that an exception is pending.
pub(super) fn define_own_property(vm: &mut Vm, args: &[JsValue]) -> Option<Result<(), String>> {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let key = to_property_key(vm, args.get(1).unwrap_or(&JsValue::Undefined))?;
    let descriptor = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    if !matches!(descriptor, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        let error = vm.make_type_error(&alloc::format!(
            "Property description must be an object: {}", descriptor.to_js_string()));
        vm.throw_native(error);
        return None;
    }
    let mut fields = [None, None, None, None, None, None];
    for (field, name) in fields.iter_mut().zip(["enumerable", "configurable", "value", "writable", "get", "set"]) {
        *field = descriptor_field(vm, &descriptor, name);
        if vm.pending_exception.is_some() {
            return None;
        }
    }
    let [enumerable, configurable, value, writable, get, set] = fields;
    let flag = |field: Option<JsValue>| field.map(|value| value.to_boolean());
    let (enumerable, configurable, writable) = (flag(enumerable), flag(configurable), flag(writable));
    for (name, function) in [("Getter", &get), ("Setter", &set)] {
        if let Some(function) = function.as_ref().filter(|f| !f.is_function() && !matches!(f, JsValue::Undefined)) {
            let error = vm.make_type_error(&alloc::format!("{name} must be a function: {}", function.to_js_string()));
            vm.throw_native(error);
            return None;
        }
    }
    let (accessor, data) = (get.is_some() || set.is_some(), value.is_some() || writable.is_some());
    if accessor && data {
        let error = vm.make_type_error(
            "Invalid property descriptor. Cannot both specify accessors and a value or writable attribute");
        vm.throw_native(error);
        return None;
    }

    if super::native_proxy::is_proxy(&target) {
        let descriptor = args[2].clone();
        return super::native_proxy::proxy_define_property(vm, &target, &key, &descriptor).map(|done| {
            if done { Ok(()) } else { Err(alloc::format!("'defineProperty' on proxy: trap returned falsish for property '{key}'")) }
        });
    }

    if key == "prototype" && target.is_function() {
        vm.get_property_with_proto(&target, &key);
    }
    let existing = existing_property_for_define(&target, &key);
    match &existing {
        None => {
            let closed = match &target {
                JsValue::Object(object) => object.borrow().properties.has(&crate::table::NON_EXTENSIBLE),
                JsValue::Array(array) => array.borrow().properties.has(&crate::table::NON_EXTENSIBLE),
                _ => false,
            };
            if closed {
                return Some(Err(alloc::format!("Cannot define property {key}, object is not extensible")));
            }
        }
        Some(old) if !old.configurable => {
            let same = |new: &Option<JsValue>, old: Option<&JsValue>| {
                new.as_ref().map_or(true, |new| same_value(new, old.unwrap_or(&JsValue::Undefined)))
            };
            let refused = configurable == Some(true)
                || enumerable.is_some_and(|new| new != old.enumerable)
                || if old.is_accessor() {
                    data || !same(&get, old.getter()) || !same(&set, old.setter())
                } else {
                    accessor
                        || !old.writable
                            && (writable == Some(true) || value.as_ref().is_some_and(|new| !same_value(new, &old.value)))
                };
            if refused {
                return Some(Err(alloc::format!("Cannot redefine property: {}", super::native_string::shown_key(&key))));
            }
        }
        _ => {}
    }

    // Fields the descriptor leaves out keep their current state.
    let old = existing.as_ref();
    let mut prop = if accessor || !data && old.is_some_and(|old| old.is_accessor()) {
        let pick = |new: Option<JsValue>, old: Option<JsValue>| match new {
            Some(new) => Some(new).filter(|value| value.is_function()),
            None => old,
        };
        Property::accessor(
            pick(get, old.and_then(|p| p.getter().cloned())),
            pick(set, old.and_then(|p| p.setter().cloned())),
        )
    } else {
        let old = old.filter(|old| !old.is_accessor());
        let mut prop = Property::data(value.or_else(|| old.map(|p| p.value.clone())).unwrap_or(JsValue::Undefined));
        prop.writable = writable.or(old.map(|p| p.writable)).unwrap_or(false);
        prop
    };
    prop.enumerable = enumerable.or(old.map(|p| p.enumerable)).unwrap_or(false);
    prop.configurable = configurable.or(old.map(|p| p.configurable)).unwrap_or(false);
    {
        match &target {
            JsValue::Object(target_obj) => {
                let mut target = target_obj.borrow_mut();
                target.define_descriptor(key, prop);
            }
            JsValue::Array(arr) => {
                // For arrays: accessor properties go in .properties,
                // data properties can go in .elements if numeric
                if prop.is_accessor() {
                    let idx = key.parse::<usize>().ok();
                    let mut a = arr.borrow_mut();
                    a.properties.insert(key, prop);
                    if let Some(idx) = idx {
                        if idx >= a.length {
                            a.length = idx + 1;
                        }
                    }
                } else if let Ok(idx) = key.parse::<usize>() {
                    // Store as data in elements, but also keep descriptor in properties
                    // so that getOwnPropertyDescriptor works correctly
                    let mut a = arr.borrow_mut();
                    a.elements.insert(idx, prop.value.clone());
                    if idx >= a.length {
                        a.length = idx + 1;
                    }
                    a.properties.insert(key, prop);
                } else if key == "length" {
                    let mut a = arr.borrow_mut();
                    if let JsValue::Number(n) = &prop.value {
                        a.set_length(*n as usize);
                    }
                    let mut stored = prop;
                    stored.value = JsValue::Number(a.length as f64);
                    stored.enumerable = false;
                    stored.configurable = false;
                    a.properties.insert(key, stored);
                } else {
                    arr.borrow_mut().properties.insert(key, prop);
                }
            }
            JsValue::Function(f) => {
                let deleted_builtin_key = function_deleted_builtin_key(&key);
                if prop.is_accessor() {
                    // Store getter/setter as __get_key / __set_key pattern
                    let mut func = f.borrow_mut();
                    func.own_props.remove(&deleted_builtin_key);
                    for (prefix, accessor) in [("__get_", prop.getter()), ("__set_", prop.setter())] {
                        let slot = alloc::format!("{prefix}{key}");
                        match accessor {
                            Some(accessor) => {
                                func.own_props.insert(slot, accessor.clone());
                            }
                            None => {
                                func.own_props.remove(&slot);
                            }
                        }
                    }
                    func.own_props.remove(&key);
                    func.own_props.insert(
                        function_desc_flag_key(&key, "enumerable"),
                        JsValue::Bool(prop.enumerable),
                    );
                    func.own_props.insert(
                        function_desc_flag_key(&key, "configurable"),
                        JsValue::Bool(prop.configurable),
                    );
                } else {
                    let mut func = f.borrow_mut();
                    func.own_props.remove(&deleted_builtin_key);
                    if key == "prototype" {
                        match &prop.value {
                            JsValue::Object(proto) => func.prototype = Some(proto.clone()),
                            _ => func.prototype = None,
                        }
                    }
                    for prefix in ["__get_", "__set_"] {
                        func.own_props.remove(&alloc::format!("{prefix}{key}"));
                    }
                    func.own_props.insert(key.clone(), prop.value);
                    func.own_props.insert(
                        function_desc_flag_key(&key, "writable"),
                        JsValue::Bool(prop.writable),
                    );
                    func.own_props.insert(
                        function_desc_flag_key(&key, "enumerable"),
                        JsValue::Bool(prop.enumerable),
                    );
                    func.own_props.insert(
                        function_desc_flag_key(&key, "configurable"),
                        JsValue::Bool(prop.configurable),
                    );
                }
            }
            _ => {}
        }
    }
    Some(Ok(()))
}

pub fn object_get_prototype_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if matches!(args.first(), None | Some(JsValue::Null | JsValue::Undefined)) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    match args.first() {
        Some(v @ JsValue::Object(obj)) => {
            // Proxy receivers must dispatch through the getPrototypeOf trap
            // (or fall through to the target object).
            let is_proxy =
                obj.borrow().internal_tag.as_deref() == Some(super::native_proxy::PROXY_TAG);
            if is_proxy {
                let v_clone = v.clone();
                return super::native_proxy::proxy_get_prototype_of(vm, &v_clone)
                    .unwrap_or(JsValue::Undefined);
            }
            if Rc::ptr_eq(obj, &vm.object_proto) {
                return JsValue::Null;
            }
            let o = obj.borrow();
            object_prototype_value(vm, &o)
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            match a.properties.get("__proto__") {
                Some(prop) => prop.value.clone(),
                None => JsValue::Object(a.prototype.as_ref().unwrap_or(&vm.array_proto).clone()),
            }
        }
        Some(JsValue::Function(func)) => func
            .borrow()
            .object_proto
            .clone()
            .unwrap_or_else(|| JsValue::Object(vm.function_proto.clone())),
        Some(value) if super::is_symbol_value(value) => JsValue::Object(vm.symbol_proto.clone()),
        Some(JsValue::BigInt(_)) => JsValue::Object(vm.bigint_proto.clone()),
        Some(JsValue::String(_)) => JsValue::Object(vm.string_proto.clone()),
        Some(JsValue::Number(_)) => JsValue::Object(vm.number_proto.clone()),
        Some(JsValue::Bool(_)) => JsValue::Object(vm.boolean_proto.clone()),
        _ => JsValue::Null,
    }
}

// ═══════════════════════════════════════════════════════════
// Additional Object static methods
// ═══════════════════════════════════════════════════════════

/// `Object.fromEntries(iterable)` — create object from [key, value] pairs.
pub fn object_from_entries(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    if matches!(source, JsValue::Undefined | JsValue::Null) {
        let error = vm.make_type_error(&alloc::format!("{} is not iterable", source.to_js_string()));
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let result = JsValue::new_object();
    for entry in super::native_map::collect_iterable_entries(vm, &source) {
        let key = vm.get_property_invoking_getter(&entry, "0");
        let value = vm.get_property_invoking_getter(&entry, "1");
        let Some(key) = to_property_key(vm, &key) else { return JsValue::Undefined };
        result.set_property(key, value);
    }
    result
}

/// `Object.is(value1, value2)` — SameValue comparison.
pub fn object_is(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let a = args.first().cloned().unwrap_or(JsValue::Undefined);
    let b = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    JsValue::Bool(same_value(&a, &b))
}

pub(super) fn same_value(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Undefined, JsValue::Undefined) => true,
        (JsValue::Null, JsValue::Null) => true,
        (JsValue::Bool(x), JsValue::Bool(y)) => x == y,
        (JsValue::Number(x), JsValue::Number(y)) => {
            if x.is_nan() && y.is_nan() {
                return true;
            }
            if *x == 0.0 && *y == 0.0 {
                return x.is_sign_positive() == y.is_sign_positive();
            }
            x.to_bits() == y.to_bits()
        }
        (JsValue::String(x), JsValue::String(y)) => x == y,
        (JsValue::Object(x), JsValue::Object(y)) => Rc::ptr_eq(x, y),
        (JsValue::Array(x), JsValue::Array(y)) => Rc::ptr_eq(x, y),
        (JsValue::Function(x), JsValue::Function(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

fn prototype_slots_equal(
    current: &Option<Rc<RefCell<JsObject>>>,
    new_proto: &Option<Rc<RefCell<JsObject>>>,
) -> bool {
    match (current, new_proto) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

fn would_create_prototype_cycle(
    target: &Rc<RefCell<JsObject>>,
    new_proto: &Option<Rc<RefCell<JsObject>>>,
) -> bool {
    let mut current = new_proto.clone();
    let mut seen = Vec::new();
    while let Some(obj) = current {
        if Rc::ptr_eq(&obj, target) {
            return true;
        }
        let ptr = Rc::as_ptr(&obj) as usize;
        if seen.contains(&ptr) {
            return false;
        }
        seen.push(ptr);
        current = obj.borrow().prototype.clone();
    }
    false
}

pub(crate) fn set_prototype_of_internal(
    vm: &mut Vm,
    obj: &Rc<RefCell<JsObject>>,
    new_proto: Option<Rc<RefCell<JsObject>>>,
) -> bool {
    let current = obj.borrow().prototype.clone();
    if new_proto.is_some() && prototype_slots_equal(&current, &new_proto) {
        return true;
    }
    if Rc::ptr_eq(obj, &vm.object_proto) {
        return false;
    }
    if would_create_prototype_cycle(obj, &new_proto) {
        return false;
    }
    {
        let mut o = obj.borrow_mut();
        // An empty slot alone stands for the usual prototype.
        if new_proto.is_none() {
            o.properties.insert(String::from(HIDDEN_NULL_PROTO), Property::hidden(JsValue::Bool(true)));
        } else {
            o.properties.remove(HIDDEN_NULL_PROTO);
            o.properties.remove(HIDDEN_PROTO_OVERRIDE);
        }
        o.prototype = new_proto;
        // Prototype change reshapes the property-resolution chain — any
        // inline cache that observed the old prototype must be invalidated.
        o.invalidate_shape();
    }
    true
}

/// `Object.setPrototypeOf(obj, proto)` — set __proto__.
pub fn object_set_prototype_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let obj = args.first().cloned().unwrap_or(JsValue::Undefined);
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
    match &obj {
        JsValue::Object(o) => {
            match &new_proto {
                Some(JsValue::Object(p)) => {
                    if !set_prototype_of_internal(vm, o, Some(p.clone())) {
                        let err = vm.make_type_error("Cannot set prototype");
                        vm.throw_native(err);
                        return JsValue::Undefined;
                    }
                    let mut obj = o.borrow_mut();
                    obj.properties.remove(HIDDEN_PROTO_OVERRIDE);
                    obj.properties.remove(HIDDEN_NULL_PROTO);
                    obj.invalidate_shape();
                }
                Some(proto) => {
                    vm.foreign_prototypes = true;
                    let mut obj = o.borrow_mut();
                    obj.prototype = None;
                    obj.properties.insert(
                        String::from(HIDDEN_PROTO_OVERRIDE),
                        Property::hidden(proto.clone()),
                    );
                    obj.properties.remove(HIDDEN_NULL_PROTO);
                    obj.invalidate_shape();
                }
                None => {
                    let mut obj = o.borrow_mut();
                    obj.prototype = None;
                    obj.properties.insert(
                        String::from(HIDDEN_PROTO_OVERRIDE),
                        Property::hidden(JsValue::Null),
                    );
                    obj.properties.insert(
                        String::from(HIDDEN_NULL_PROTO),
                        Property::hidden(JsValue::Bool(true)),
                    );
                    obj.invalidate_shape();
                }
            }
            obj
        }
        JsValue::Array(arr) => {
            {
                let mut a = arr.borrow_mut();
                match new_proto {
                    Some(JsValue::Object(proto)) => {
                        a.properties.remove("__proto__");
                        a.prototype = (!Rc::ptr_eq(&proto, &vm.array_proto)).then_some(proto);
                    }
                    Some(proto) => {
                        a.properties
                            .insert(String::from("__proto__"), Property::hidden(proto));
                    }
                    None => {
                        a.properties
                            .insert(String::from("__proto__"), Property::hidden(JsValue::Null));
                    }
                }
            }
            obj
        }
        JsValue::Function(f) => {
            let mut link = new_proto.clone();
            while let Some(JsValue::Function(parent)) = &link {
                if Rc::ptr_eq(parent, f) {
                    vm.throw_native(vm.make_type_error("Cyclic __proto__ value"));
                    return JsValue::Undefined;
                }
                let next = parent.borrow().object_proto.clone();
                link = next;
            }
            match new_proto {
                Some(proto) => f.borrow_mut().object_proto = Some(proto),
                None => f.borrow_mut().object_proto = None,
                Some(_) => unreachable!(),
            }
            obj
        }
        _ => obj,
    }
}

/// `Object.getOwnPropertyNames(obj)` — all own property names (including non-enumerable).
pub fn object_get_own_property_names(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            let mut keys: Vec<JsValue> = Vec::new();
            if let Some(s) = boxed_string_value(&o) {
                for i in 0..s.chars().count() {
                    keys.push(JsValue::String(format_usize(i).into()));
                }
                keys.push(JsValue::String(String::from("length").into()));
            }
            keys.extend(
                o.own_property_names()
                    .into_iter()
                    .filter(|k| !(k == "length" && boxed_string_value(&o).is_some()))
                    .map(JsValue::string),
            );
            JsValue::new_array(keys)
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            let mut keys: Vec<JsValue> = a
                .elements
                .keys()
                .map(|&i| JsValue::String(format_usize(i).into()))
                .collect();
            // Also include non-numeric property names
            for key in a.properties.keys() {
                let internal = matches!(key.as_str(), "length" | "__proto__" | "__non_extensible__");
                if key.parse::<usize>().is_err() && !internal && !key.starts_with("__symbol_") {
                    keys.push(JsValue::String(key.clone()));
                }
            }
            keys.push(JsValue::String(String::from("length").into()));
            JsValue::new_array(keys)
        }
        Some(JsValue::Function(f)) => {
            let func = f.borrow();
            let mut keys: Vec<JsValue> = Vec::new();
            if !function_builtin_deleted(&func, "length") {
                keys.push(JsValue::String(String::from("length").into()));
            }
            if !function_builtin_deleted(&func, "name") {
                keys.push(JsValue::String(String::from("name").into()));
            }
            if !func.kind.is_arrow() && !function_builtin_deleted(&func, "prototype") {
                keys.push(JsValue::String(String::from("prototype").into()));
            }
            for k in function_public_own_prop_names(&func) {
                if k != "length" && k != "name" && k != "prototype" {
                    keys.push(JsValue::String(k.into()));
                }
            }
            JsValue::new_array(keys)
        }
        Some(JsValue::String(s)) => {
            let mut keys: Vec<JsValue> = (0..s.chars().count())
                .map(|i| JsValue::String(format_usize(i).into()))
                .collect();
            keys.push(JsValue::String(String::from("length").into()));
            JsValue::new_array(keys)
        }
        _ => JsValue::new_array(Vec::new()),
    }
}

/// `Object.getOwnPropertyDescriptor(obj, key)`.
pub fn object_get_own_property_descriptor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let key = match args.get(1) {
        Some(v) => match to_property_key(vm, v) {
            Some(k) => k,
            None => return JsValue::Undefined,
        },
        None => String::new(),
    };
    match args.first() {
        Some(value) if super::native_proxy::is_proxy(value) => {
            let proxy = value.clone();
            super::native_proxy::proxy_descriptor(vm, &proxy, &key)
        }
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(&key) {
                prop_to_descriptor(announced(&o, &key).as_ref().filter(|_| !prop.is_accessor()).unwrap_or(prop))
            } else if let Some(value) = super::try_parse_index(&key)
                .and_then(|index| super::native_typed_array::typed_array_get_index(&o, index))
            {
                prop_to_descriptor(&Property::data(value))
            } else if let Some(s) = boxed_string_value(&o) {
                string_exotic_own_property_descriptor(&s, &key)
                    .map(|p| prop_to_descriptor(&p))
                    .unwrap_or(JsValue::Undefined)
            } else {
                JsValue::Undefined
            }
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            // Check properties first (for accessor descriptors set via defineProperty)
            if let Some(prop) = a.properties.get(&key) {
                return prop_to_descriptor(prop);
            }
            // Check numeric elements
            if let Ok(idx) = key.parse::<usize>() {
                if let Some(val) = a.elements.get(&idx) {
                    return prop_to_descriptor(&Property::data(val.clone()));
                }
            }
            // Built-in: length
            if key == "length" {
                return prop_to_descriptor(&Property {
                    order: 0,
                    value: JsValue::Number(a.length as f64),
                    writable: true,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                });
            }
            JsValue::Undefined
        }
        Some(target @ JsValue::Function(fn_rc)) => {
            if key == "prototype" {
                vm.get_property_with_proto(target, &key);
            }
            fn_get_own_property_descriptor(fn_rc, &key)
        }
        Some(JsValue::String(s)) => string_exotic_own_property_descriptor(s, &key)
            .map(|p| prop_to_descriptor(&p))
            .unwrap_or(JsValue::Undefined),
        _ => JsValue::Undefined,
    }
}

/// Hidden slot of a host object: its data properties that scripts must see as
/// accessors, by name. Reading them stays as fast as reading data.
pub const ANNOUNCED: &str = "\0announced";

fn announced(object: &JsObject, key: &str) -> Option<Property> {
    let JsValue::Object(told) = &object.properties.get(ANNOUNCED)?.value else { return None };
    let told = told.borrow();
    told.properties.get(key).cloned()
}

/// Get own property descriptor for Function objects.
/// Handles built-in properties (`name`, `length`, `prototype`) and own_props
/// including static accessor workaround keys (`__get_`/`__set_`).
fn fn_get_own_property_descriptor(fn_rc: &Rc<RefCell<JsFunction>>, key: &str) -> JsValue {
    let func = fn_rc.borrow();
    // Check for static accessor (stored as __get_<name> / __set_<name>)
    let get_key = alloc::format!("__get_{}", key);
    let set_key = alloc::format!("__set_{}", key);
    let has_getter = func.own_props.contains_key(&get_key);
    let has_setter = func.own_props.contains_key(&set_key);
    if has_getter || has_setter {
        let getter = func.own_props.get(&get_key).cloned();
        let setter = func.own_props.get(&set_key).cloned();
        let mut prop = Property::accessor(getter, setter);
        prop.enumerable = function_descriptor_flag(&func, key, "enumerable", true);
        prop.configurable = function_descriptor_flag(&func, key, "configurable", true);
        return prop_to_descriptor(&prop);
    }
    // Check regular own_props first
    if let Some(val) = func.own_props.get(key) {
        let prop = Property {
            order: 0,
            value: val.clone(),
            writable: function_descriptor_flag(&func, key, "writable", true),
            enumerable: function_descriptor_flag(&func, key, "enumerable", true),
            configurable: function_descriptor_flag(&func, key, "configurable", true),
            accessors: None,
        };
        return prop_to_descriptor(&prop);
    }
    // Built-in function properties (ES2023 §10.2.4, §20.2.4)
    match key {
        "name" => {
            if function_builtin_deleted(&func, "name") {
                return JsValue::Undefined;
            }
            let name_val = func
                .name
                .as_ref()
                .map(|n| JsValue::String(n.clone().into()))
                .unwrap_or(JsValue::String(String::new().into()));
            prop_to_descriptor(&Property {
                order: 0,
                value: name_val,
                writable: false,
                enumerable: false,
                configurable: true,
                accessors: None,
            })
        }
        "length" => {
            if function_builtin_deleted(&func, "length") {
                return JsValue::Undefined;
            }
            let len = func.arity.map_or(func.params.len(), |n| n as usize);
            prop_to_descriptor(&Property {
                order: 0,
                value: JsValue::Number(len as f64),
                writable: false,
                enumerable: false,
                configurable: true,
                accessors: None,
            })
        }
        "prototype" => {
            if func.kind.is_arrow() || function_builtin_deleted(&func, "prototype") {
                return JsValue::Undefined; // Arrow functions have no .prototype
            }
            let proto_val = if let Some(ref proto) = func.prototype {
                JsValue::Object(proto.clone())
            } else {
                // Don't auto-create prototype here; just report what exists.
                return JsValue::Undefined;
            };
            prop_to_descriptor(&Property {
                order: 0,
                value: proto_val,
                writable: true,
                enumerable: false,
                configurable: false,
                accessors: None,
            })
        }
        _ => JsValue::Undefined,
    }
}

/// `Object.getOwnPropertyDescriptors(obj)`.
pub fn object_get_own_property_descriptors(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if matches!(args.first(), None | Some(JsValue::Null | JsValue::Undefined)) {
        let err = vm.make_type_error("Cannot convert undefined or null to object");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let result = JsValue::new_object();
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            if let Some(s) = boxed_string_value(&o) {
                for i in 0..s.chars().count() {
                    if let Some(prop) = string_exotic_own_property_descriptor(&s, &format_usize(i))
                    {
                        result.set_property(format_usize(i), prop_to_descriptor(&prop));
                    }
                }
                if let Some(prop) = string_exotic_own_property_descriptor(&s, "length") {
                    result.set_property(String::from("length"), prop_to_descriptor(&prop));
                }
            }
            for (key, prop) in &o.properties {
                let desc = prop_to_descriptor(prop);
                result.set_property(key.clone().into(), desc);
            }
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            for (idx, value) in &a.elements {
                let desc = prop_to_descriptor(&Property::data(value.clone()));
                result.set_property(format_usize(*idx), desc);
            }
            for (key, prop) in &a.properties {
                let desc = prop_to_descriptor(prop);
                result.set_property(key.clone().into(), desc);
            }
            result.set_property(
                String::from("length"),
                prop_to_descriptor(&Property {
                    order: 0,
                    value: JsValue::Number(a.length as f64),
                    writable: true,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                }),
            );
        }
        Some(target @ JsValue::Function(func)) => {
            vm.get_property_with_proto(target, "prototype");
            let f = func.borrow();
            let length_desc = fn_get_own_property_descriptor(func, "length");
            if !matches!(length_desc, JsValue::Undefined) {
                result.set_property(String::from("length"), length_desc);
            }
            let name_desc = fn_get_own_property_descriptor(func, "name");
            if !matches!(name_desc, JsValue::Undefined) {
                result.set_property(String::from("name"), name_desc);
            }
            if !f.kind.is_arrow() {
                let proto_desc = fn_get_own_property_descriptor(func, "prototype");
                if !matches!(proto_desc, JsValue::Undefined) {
                    result.set_property(String::from("prototype"), proto_desc);
                }
            }
            for key in function_public_own_prop_names(&f) {
                let desc = fn_get_own_property_descriptor(func, &key);
                result.set_property(key.into(), desc);
            }
        }
        Some(JsValue::String(s)) => {
            for i in 0..s.chars().count() {
                if let Some(prop) = string_exotic_own_property_descriptor(s, &format_usize(i)) {
                    result.set_property(format_usize(i), prop_to_descriptor(&prop));
                }
            }
            if let Some(prop) = string_exotic_own_property_descriptor(s, "length") {
                result.set_property(String::from("length"), prop_to_descriptor(&prop));
            }
        }
        _ => {}
    }
    result
}

fn prop_to_descriptor(prop: &Property) -> JsValue {
    let desc = JsValue::new_object();
    if prop.is_accessor() {
        desc.set_property(String::from("get"), prop.getter().cloned().unwrap_or(JsValue::Undefined));
        desc.set_property(String::from("set"), prop.setter().cloned().unwrap_or(JsValue::Undefined));
    } else {
        desc.set_property(String::from("value"), prop.value.clone());
        desc.set_property(String::from("writable"), JsValue::Bool(prop.writable));
    }
    desc.set_property(String::from("enumerable"), JsValue::Bool(prop.enumerable));
    desc.set_property(
        String::from("configurable"),
        JsValue::Bool(prop.configurable),
    );
    desc
}

/// `Object.preventExtensions(obj)`.
pub fn object_prevent_extensions(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().and_then(|value| super::native_proxy::proxy_integrity(vm, value, "preventExtensions")) {
        Some(Err(target)) => {
            object_prevent_extensions(vm, &[target]);
            return args[0].clone();
        }
        Some(Ok(done)) => {
            if !done && vm.pending_exception.is_none() {
                let error = vm.make_type_error("'preventExtensions' on proxy: trap returned falsish");
                vm.throw_native(error);
            }
            return args[0].clone();
        }
        None => {}
    }
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let mut o = obj.borrow_mut();
            o.properties.insert(
                String::from("__non_extensible__"),
                crate::value::Property {
                    order: 0,
                    value: JsValue::Bool(true),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                },
            );
        }
        Some(JsValue::Array(arr)) => {
            arr.borrow_mut().properties.insert(
                String::from("__non_extensible__"),
                crate::value::Property {
                    order: 0,
                    value: JsValue::Bool(true),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                },
            );
        }
        _ => {}
    }
    args.first().cloned().unwrap_or(JsValue::Undefined)
}

/// `Object.isExtensible(obj)`.
pub fn object_is_extensible(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().and_then(|value| super::native_proxy::proxy_integrity(vm, value, "isExtensible")) {
        Some(Err(target)) => return object_is_extensible(vm, &[target]),
        Some(Ok(answer)) => return JsValue::Bool(answer),
        None => {}
    }
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            JsValue::Bool(!o.properties.has(&crate::table::NON_EXTENSIBLE))
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            JsValue::Bool(!a.properties.has(&crate::table::NON_EXTENSIBLE))
        }
        Some(JsValue::Function(_)) => JsValue::Bool(true),
        _ => JsValue::Bool(false),
    }
}

/// `Object.seal(obj)` — make all properties non-configurable.
pub fn object_seal(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().and_then(|value| super::native_proxy::proxy_integrity(vm, value, "preventExtensions")) {
        Some(Err(target)) => {
            object_seal(vm, &[target]);
            return args[0].clone();
        }
        Some(Ok(done)) => {
            if !done && vm.pending_exception.is_none() {
                let error = vm.make_type_error("'preventExtensions' on proxy: trap returned falsish");
                vm.throw_native(error);
            }
            return args[0].clone();
        }
        None => {}
    }
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let mut o = obj.borrow_mut();
            let keys: Vec<JsStr> = o.properties.keys().cloned().collect();
            for key in keys {
                if let Some(prop) = o.properties.get_mut(&key) {
                    prop.configurable = false;
                }
            }
            o.properties.insert(
                String::from("__non_extensible__"),
                crate::value::Property {
                    order: 0,
                    value: JsValue::Bool(true),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                },
            );
        }
        Some(JsValue::Array(arr)) => {
            let mut a = arr.borrow_mut();
            let element_keys: Vec<usize> = a.elements.keys().copied().collect();
            for idx in element_keys {
                let key = format_usize(idx);
                let value = a.elements.get(&idx).cloned().unwrap_or(JsValue::Undefined);
                let prop = a
                    .properties
                    .get_or_insert_with(key, || Property::data(value));
                prop.configurable = false;
            }
            let current_len = a.length;
            let len_prop = a
                .properties
                .get_or_insert_with(String::from("length"), || Property {
                    order: 0,
                    value: JsValue::Number(current_len as f64),
                    writable: true,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                });
            len_prop.value = JsValue::Number(current_len as f64);
            len_prop.configurable = false;
            a.properties.insert(
                String::from("__non_extensible__"),
                crate::value::Property {
                    order: 0,
                    value: JsValue::Bool(true),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessors: None,
                },
            );
        }
        _ => {}
    }
    args.first().cloned().unwrap_or(JsValue::Undefined)
}

/// `Object.isSealed(obj)`.
pub fn object_is_sealed(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().and_then(|value| super::native_proxy::proxy_integrity(vm, value, "isExtensible")) {
        Some(Err(target)) => return object_is_sealed(vm, &[target]),
        Some(Ok(answer)) => if answer { return JsValue::Bool(false) },
        None => {}
    }
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            let all_non_configurable = o.properties.values().all(|p| !p.configurable);
            JsValue::Bool(all_non_configurable && o.properties.has(&crate::table::NON_EXTENSIBLE))
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            let all_elements_sealed = a.elements.keys().all(|idx| {
                let key = format_usize(*idx);
                a.properties.get(&key).is_some_and(|p| !p.configurable)
            });
            let length_sealed = a.properties.get("length").is_none_or(|p| !p.configurable);
            JsValue::Bool(
                a.properties.has(&crate::table::NON_EXTENSIBLE)
                    && all_elements_sealed
                    && length_sealed,
            )
        }
        _ => JsValue::Bool(true),
    }
}

/// `Object.isFrozen(obj)`.
pub fn object_is_frozen(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().and_then(|value| super::native_proxy::proxy_integrity(vm, value, "isExtensible")) {
        Some(Err(target)) => return object_is_frozen(vm, &[target]),
        Some(Ok(answer)) => if answer { return JsValue::Bool(false) },
        None => {}
    }
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            let all_frozen = o
                .properties
                .values()
                .all(|p| (p.is_accessor() || !p.writable) && !p.configurable);
            JsValue::Bool(all_frozen && o.properties.has(&crate::table::NON_EXTENSIBLE))
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            let all_elements_frozen = a.elements.keys().all(|idx| {
                let key = format_usize(*idx);
                a.properties
                    .get(&key)
                    .is_some_and(|p| !p.is_accessor() && !p.writable && !p.configurable)
            });
            let length_frozen = a
                .properties
                .get("length")
                .is_some_and(|p| !p.writable && !p.configurable);
            JsValue::Bool(
                a.properties.has(&crate::table::NON_EXTENSIBLE)
                    && all_elements_frozen
                    && length_frozen,
            )
        }
        _ => JsValue::Bool(true),
    }
}

/// `Object.hasOwn(obj, key)` — static version of hasOwnProperty.
pub fn object_has_own(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let key = match args.get(1) {
        Some(v) => match to_property_key(vm, v) {
            Some(k) => k,
            None => return JsValue::Undefined,
        },
        None => String::new(),
    };
    match args.first() {
        Some(value) if super::native_proxy::is_proxy(value) => {
            let proxy = value.clone();
            JsValue::Bool(!super::native_proxy::proxy_descriptor(vm, &proxy, &key).is_undefined())
        }
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            JsValue::Bool(
                o.has_own(&key)
                    || boxed_string_value(&o)
                        .map(|s| string_exotic_own_property_descriptor(&s, &key).is_some())
                        .unwrap_or(false),
            )
        }
        Some(JsValue::Array(arr)) => {
            let a = arr.borrow();
            if let Some(idx) = super::try_parse_index(&key) {
                JsValue::Bool(a.has(idx))
            } else {
                JsValue::Bool(key == "length" || a.properties.contains_key(&key))
            }
        }
        Some(JsValue::String(s)) => {
            JsValue::Bool(string_exotic_own_property_descriptor(s, &key).is_some())
        }
        Some(JsValue::Function(f)) => {
            let func = f.borrow();
            JsValue::Bool(
                func.own_props.contains_key(&key)
                    || key == "name"
                    || key == "length"
                    || (key == "prototype" && !func.kind.is_arrow()),
            )
        }
        _ => JsValue::Bool(false),
    }
}

/// `Object.defineProperties(obj, descriptors)`.
/// ECMAScript ObjectDefineProperties: enumerable own keys, symbols after names.
pub fn object_define_properties(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let Some(JsValue::Object(list)) = args.get(1) else { return target };
    let source = JsValue::Object(list.clone());
    let keys: Vec<JsStr> = {
        let list = list.borrow();
        let symbols = list.own_symbol_keys();
        let shown = |key: &JsStr| list.properties.get(key.as_str()).is_some_and(|p| p.enumerable);
        list.keys().into_iter().chain(symbols.into_iter().filter(shown)).collect()
    };
    // Nothing changes if reading one of them fails.
    let mut descriptors = Vec::with_capacity(keys.len());
    for key in keys {
        let descriptor = vm.get_property_invoking_getter(&source, key.as_str());
        if vm.pending_exception.is_some() {
            return target;
        }
        descriptors.push((key, descriptor));
    }
    for (key, descriptor) in descriptors {
        object_define_property(vm, &[target.clone(), JsValue::String(key.into()), descriptor]);
        if vm.pending_exception.is_some() {
            break;
        }
    }
    target
}

/// `Object.getOwnPropertySymbols(obj)` — returns symbol-keyed property names.
pub fn object_get_own_property_symbols(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            let syms: Vec<JsValue> = o
                .own_symbol_keys()
                .into_iter()
                .map(JsValue::string)
                .collect();
            JsValue::new_array(syms)
        }
        Some(JsValue::Array(array)) => {
            let array = array.borrow();
            let symbols = array.properties.keys().filter(|key| key.starts_with("__symbol_"));
            JsValue::new_array(symbols.map(|key| JsValue::String(key.clone())).collect())
        }
        Some(JsValue::Function(function)) => {
            let function = function.borrow();
            let mut symbols: Vec<JsValue> = Vec::new();
            for key in function.own_props.keys() {
                let accessor = key.strip_prefix("__get_").or_else(|| key.strip_prefix("__set_"));
                let key = JsValue::String(accessor.unwrap_or(key.as_str()).into());
                if matches!(&key, JsValue::String(key) if key.starts_with("__symbol_")) && !symbols.iter().any(|k| k.strict_eq(&key)) {
                    symbols.push(key);
                }
            }
            JsValue::new_array(symbols)
        }
        _ => JsValue::new_array(Vec::new()),
    }
}

// ── Helpers ──

fn format_usize(n: usize) -> String {
    use alloc::format;
    format!("{}", n)
}

#[cfg(test)]
#[test]
fn builtins_name_their_type() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        const name = value => Object.prototype.toString.call(value).slice(8, -1);
        console.log([new Set, new Map, new WeakSet, new WeakMap, Promise.resolve(), new Error('x'), new TypeError('y'), new Date, /a/].map(name).join());
        console.log([new Proxy([], {}), new Proxy(function () {}, {}), new Proxy({}, {}), (function* () {})(), Reflect, 1n, Symbol()].map(name).join());
        console.log((function () { return name(arguments) })(), name(Object.create(new Error('z'))), name({ stack: 1 }),
            new WeakMap().constructor === WeakMap, Object.keys(WeakMap.prototype).length);
    "#);
    assert_eq!(engine.console_output(), [
        "Set,Map,WeakSet,WeakMap,Promise,Error,Error,Date,RegExp", "Array,Function,Object,Generator,Reflect,BigInt,Symbol",
        "Arguments Object Object true 0",
    ]);
}

#[cfg(test)]
#[test]
fn arrays_and_functions_serve_as_prototypes() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        const list = [1, 2, 3]; list.extra = { k: 1 };
        const one = Object.create(list), two = Object.create(one);
        console.log(two.length, two[1], two.slice(0).concat(two.extra).length, two.slice(1).join(), 1 in two, 7 in two);
        console.log(list.isPrototypeOf(two), Object.getPrototypeOf(one) === list, one instanceof Array, Array.isArray(one));
        one.own = 1; const keys = []; for (const key in one) keys.push(key); console.log(keys.join());
        const literal = { __proto__: [8, 9] }; console.log(literal[1], literal.map(x => x + 1).join());
        class Base { static make() { return new this } } const made = Object.create(Base); console.log(typeof made.make, made instanceof Function);
        console.log('x'.anchor('"'), 'y'.bold(), ''.link.length);
    "#);
    assert_eq!(engine.console_output(), [
        "3 2 4 2,3 true false", "true true true false", "own,0,1,2,extra", "9 9,10", "function true",
        "<a name=\"&quot;\">x</a> <b>y</b> 1",
    ]);
}
