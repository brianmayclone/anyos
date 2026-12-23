//! Last step of building the globals: parameter counts, attributes and the
//! members that only describe a built-in object. Pages compare these when
//! they decide whether an engine needs a replacement.
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use super::native_symbol::WELL_KNOWN_TO_STRING_TAG;
use super::native_typed_array::{self as typed, TypedArrayKind};
use super::{native_fn, Vm};
use crate::value::*;

/// Owner, then its functions with a `length` other than zero.
const LENGTHS: &[(&str, &str)] = &[
    ("", "AggregateError:2 Array:1 Boolean:1 DataView:1 Date:7 Error:1 EvalError:1 FinalizationRegistry:1 \
        Float32Array:3 Float64Array:3 Function:1 Int16Array:3 Int32Array:3 Int8Array:3 Number:1 Object:1 Promise:1 \
        Proxy:2 RangeError:1 ReferenceError:1 String:1 SyntaxError:1 TypeError:1 URIError:1 Uint16Array:3 \
        Uint32Array:3 Uint8Array:3 Uint8ClampedArray:3 WeakRef:1 decodeURI:1 decodeURIComponent:1 encodeURI:1 \
        encodeURIComponent:1 escape:1 eval:1 isFinite:1 isNaN:1 parseFloat:1 parseInt:2 unescape:1"),
    ("Array", "from:1 isArray:1"),
    ("ArrayBuffer", "isView:1"),
    ("Date", "UTC:7 parse:1"),
    ("FinalizationRegistry.prototype", "register:2 unregister:1"),
    ("Map.prototype", "delete:1 forEach:1 get:1 has:1 set:2"),
    ("Number", "isFinite:1 isInteger:1 isNaN:1 isSafeInteger:1 parseFloat:1 parseInt:2"),
    ("Object", "assign:2 create:2 defineProperties:2 defineProperty:3 entries:1 freeze:1 fromEntries:1 \
        getOwnPropertyDescriptor:2 getOwnPropertyDescriptors:1 getOwnPropertyNames:1 getOwnPropertySymbols:1 \
        getPrototypeOf:1 hasOwn:2 is:2 isExtensible:1 isFrozen:1 isSealed:1 keys:1 preventExtensions:1 seal:1 \
        setPrototypeOf:2 values:1"),
    ("Promise", "all:1 allSettled:1 any:1 race:1 reject:1 resolve:1"),
    ("Promise.prototype", "catch:1 finally:1 then:2"),
    ("Proxy", "revocable:2"),
    ("Reflect", "apply:3 construct:2 defineProperty:3 deleteProperty:2 get:2 getOwnPropertyDescriptor:2 \
        getPrototypeOf:1 has:2 isExtensible:1 ownKeys:1 preventExtensions:1 set:3 setPrototypeOf:2"),
    ("Set.prototype", "add:1 delete:1 difference:1 forEach:1 has:1 intersection:1 isDisjointFrom:1 isSubsetOf:1 \
        isSupersetOf:1 symmetricDifference:1 union:1"),
    ("String", "fromCharCode:1 fromCodePoint:1 raw:1"),
    ("Symbol", "for:1 keyFor:1"),
    ("WeakMap.prototype", "delete:1 get:1 has:1 set:2"),
    ("WeakSet.prototype", "add:1 delete:1 has:1"),
];

pub(super) fn finish(vm: &mut Vm) {
    for &(path, functions) in LENGTHS {
        let (name, member) = path.split_once('.').unwrap_or((path, ""));
        let mut owner = if path.is_empty() { JsValue::Undefined } else { vm.get_global(name) };
        if !member.is_empty() {
            owner = vm.get_property_with_proto(&owner, member);
        }
        set_lengths(functions, |name| match path {
            "" => vm.globals.borrow().get(name),
            _ => match &owner {
                JsValue::Function(owner) => owner.borrow().own_props.get(name).cloned().unwrap_or(JsValue::Undefined),
                owner => owner.get_property(name),
            },
        });
    }
    let sorting = JsValue::Object(vm.typed_array_proto.clone());
    set_lengths("filter:1 map:1 sort:1", |name| sorting.get_property(name));
    let generator = JsValue::Object(vm.generator_proto.clone());
    set_lengths("next:1 return:1 throw:1", |name| generator.get_property(name));

    let globals = vm.globals.clone();
    for property in globals.borrow().properties.iter().map(|(_, property)| property) {
        match &property.value {
            JsValue::Function(function) => seal_statics(&mut function.borrow_mut()),
            _ => {}
        }
    }
    for name in ["JSON", "Math"] {
        if let JsValue::Object(object) = vm.get_global(name) {
            let mut object = object.borrow_mut();
            for property in object.properties.values_mut() {
                if !property.value.is_function() {
                    (property.writable, property.configurable) = (false, false);
                }
            }
            object.properties.insert(WELL_KNOWN_TO_STRING_TAG.into(), tag(name));
        }
    }
    if let JsValue::Object(proto) = view_prototype(vm) {
        let mut proto = proto.borrow_mut();
        proto.properties.insert(WELL_KNOWN_TO_STRING_TAG.into(), tag("DataView"));
        for name in ["buffer", "byteLength", "byteOffset"] {
            describe(&mut proto, name);
        }
    }
    describe(&mut vm.array_buffer_proto.borrow_mut(), "byteLength");
    {
        let mut proto = vm.function_proto.borrow_mut();
        for (name, value) in [("name", JsValue::String("".into())), ("length", JsValue::Number(0.0))] {
            proto.properties.insert(name.into(), Property { writable: false, ..Property::hidden(value) });
        }
        if let Some(constructor) = proto.properties.get_mut("constructor") {
            constructor.enumerable = false;
        }
    }
    finish_typed_arrays(vm);
}

fn tag(name: &str) -> Property {
    Property { writable: false, ..Property::hidden(JsValue::String(name.into())) }
}

fn view_prototype(vm: &mut Vm) -> JsValue {
    let constructor = vm.get_global("DataView");
    vm.get_property_with_proto(&constructor, "prototype")
}

fn set_lengths(functions: &str, find: impl Fn(&str) -> JsValue) {
    for entry in functions.split_ascii_whitespace() {
        let Some((name, length)) = entry.split_once(':') else { continue };
        if let JsValue::Function(function) = find(name) {
            let mut function = function.borrow_mut();
            function.arity = length.parse().ok();
            function.own_props.remove("length");
        }
    }
}

/// Methods of a constructor are not enumerable, its constants are fixed.
fn seal_statics(function: &mut JsFunction) {
    let names: alloc::vec::Vec<(String, bool)> = function.own_props.iter()
        .filter(|(name, _)| !name.starts_with("__") || name.starts_with("__symbol"))
        .map(|(name, value)| (String::from(name.as_str()), value.is_function()))
        .collect();
    for (name, method) in names {
        function.own_props.insert(format!("__desc_enumerable_{name}"), JsValue::Bool(false));
        if !method {
            function.own_props.insert(format!("__desc_writable_{name}"), JsValue::Bool(false));
            function.own_props.insert(format!("__desc_configurable_{name}"), JsValue::Bool(false));
        }
    }
}

/// Instances keep these values themselves. The prototype has the accessor
/// that scripts look for.
fn describe(proto: &mut JsObject, name: &str) {
    let getter = native_fn(&format!("get {name}"), |vm, args| {
        let name = args.first().map(JsValue::to_js_string).unwrap_or_default();
        if let JsValue::Object(object) = &vm.current_this {
            let object = object.borrow();
            if let Some(property) = object.properties.get(&name).filter(|property| !property.is_accessor()) {
                return property.value.clone();
            }
        }
        vm.throw_native(vm.make_type_error(&format!("get {name} called on an incompatible receiver")));
        JsValue::Undefined
    });
    if let JsValue::Function(getter) = &getter {
        getter.borrow_mut().bound_args.push(JsValue::String(name.into()));
    }
    let mut property = Property::accessor(Some(getter), None);
    property.enumerable = false;
    proto.properties.insert(name.into(), property);
}

fn finish_typed_arrays(vm: &mut Vm) {
    let mut base = None;
    for id in TypedArrayKind::ALL {
        let kind = TypedArrayKind::from_u8(id);
        let JsValue::Function(constructor) = vm.get_global(kind.name()) else { continue };
        let constructor = constructor.borrow();
        if let Some(proto) = &constructor.prototype {
            let size = JsValue::Number(kind.bytes_per_element() as f64);
            proto.borrow_mut().properties.insert("BYTES_PER_ELEMENT".into(), Property {
                writable: false, configurable: false, ..Property::hidden(size)
            });
        }
        base = constructor.object_proto.clone();
    }
    let Some(base) = base else { return };
    base.set_hidden_property("from".into(), super::native_fn_with_length("from", typed::typed_array_from, 1));
    base.set_hidden_property("of".into(), native_fn("of", |vm, args| {
        let class = vm.current_this.clone();
        let list = JsValue::new_array(args.to_vec());
        vm.construct_value(&class, &[list], &class).unwrap_or(JsValue::Undefined)
    }));
    let proto: Rc<RefCell<JsObject>> = vm.typed_array_proto.clone();
    let mut proto = proto.borrow_mut();
    proto.set_hidden("constructor".into(), base);
    for name in ["buffer", "byteLength", "byteOffset", "length"] {
        describe(&mut proto, name);
    }
    let mut property = Property::accessor(Some(native_fn("get [Symbol.toStringTag]", |vm, _| {
        typed::get_typed_array_info(&vm.current_this)
            .map_or(JsValue::Undefined, |(_, _, _, kind)| JsValue::String(kind.name().into()))
    })), None);
    property.enumerable = false;
    proto.properties.insert(WELL_KNOWN_TO_STRING_TAG.into(), property);
}

#[cfg(test)]
mod tests {
    use crate::JsEngine;

    fn check(source: &str, expected: &str) {
        let mut engine = JsEngine::new();
        assert_eq!(engine.eval(source).to_js_string(), expected);
    }

    #[test]
    fn built_in_objects_describe_themselves() {
        check("[Object.keys.length, parseInt.length, Map.prototype.set.length, String.fromCodePoint.length, Date.length,
            Object.keys(Array).length, Object.keys(Number).length, 'name' in Function.prototype,
            Object.prototype.toString.call(JSON), Uint8Array.of(1, 2).length, Uint8Array.prototype.BYTES_PER_ELEMENT,
            new Uint8Array(3).length, new Uint8Array(new ArrayBuffer(8), 2).byteOffset, new ArrayBuffer(5).byteLength].join()",
            "1,2,2,1,7,0,0,true,[object JSON],2,1,3,2,5");
        check("var tag = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Int8Array.prototype), Symbol.toStringTag).get;
            [tag.call(new Float32Array(1)), tag.call([]), '\\u0085a\\ufeff'.trim().length].join()", "Float32Array,,2");
    }

    #[test]
    fn error_classes_are_distinct() {
        check("var caught; try { null.x } catch (e) { caught = e }
            class Mine extends RangeError {}
            var mine = new Mine('m'), many = new AggregateError([1], 'n'), loose = RangeError('q');
            [new RangeError('a') instanceof TypeError, caught instanceof TypeError, caught.constructor === TypeError,
             Object.getOwnPropertyNames(new TypeError('x')).join('+'), mine instanceof RangeError, mine instanceof Mine,
             mine instanceof SyntaxError, String(mine), many.errors.length, many instanceof AggregateError, String(many),
             loose instanceof RangeError, TypeError.prototype.name, Object.getPrototypeOf(TypeError) === Error,
             'message' in Object.getOwnPropertyDescriptors(new Error()), new Error('c', { cause: 7 }).cause].join()",
            "false,true,true,stack+message,true,true,false,RangeError: m,1,true,AggregateError: n,true,TypeError,true,false,7");
    }

    #[test]
    fn weak_collections_take_initial_entries_and_regexp_keeps_the_last_match() {
        check("var k = {}, m = new WeakMap([[k, 5]]), s = new WeakSet([k]);
            var text = 'one-two'; /(o)n(e)/.test(text);
            var first = [RegExp.$1, RegExp.$2, RegExp['$&'], RegExp.rightContext, RegExp.$3].join('/');
            text.replace(/t(w)/, '');
            [m.get(k), s.has(k), first, RegExp.$1, RegExp.leftContext].join()", "5,true,o/e/one/-two/,w,one-");
    }
}
