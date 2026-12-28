//! Error constructor and Error.prototype.toString.

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use super::Vm;
use crate::value::*;

/// Names of the error classes derived from `Error`.
const CLASSES: &[(&str, Native)] = &[
    ("TypeError", |vm, args| construct(vm, args, "TypeError")),
    ("RangeError", |vm, args| construct(vm, args, "RangeError")),
    ("ReferenceError", |vm, args| construct(vm, args, "ReferenceError")),
    ("SyntaxError", |vm, args| construct(vm, args, "SyntaxError")),
    ("URIError", |vm, args| construct(vm, args, "URIError")),
    ("EvalError", |vm, args| construct(vm, args, "EvalError")),
    ("AggregateError", |vm, args| construct(vm, args, "AggregateError")),
];

type Native = fn(&mut Vm, &[JsValue]) -> JsValue;

/// Define `Error` and the classes derived from it.
pub(super) fn install(vm: &mut Vm) {
    let link = |constructor: &JsValue, proto: &Rc<RefCell<JsObject>>, name: &str| {
        if let JsValue::Function(function) = constructor {
            let mut function = function.borrow_mut();
            function.prototype = Some(proto.clone());
            function.own_props.insert("prototype".into(), JsValue::Object(proto.clone()));
        }
        let mut proto = proto.borrow_mut();
        proto.set_hidden("constructor".into(), constructor.clone());
        proto.set_hidden("name".into(), JsValue::String(name.into()));
        proto.set_hidden("message".into(), JsValue::String("".into()));
    };
    let base = super::native_ctor_fn("Error", |vm, args| construct(vm, args, "Error"));
    base.set_hidden_property(
        "captureStackTrace".into(),
        super::native_fn_with_length("captureStackTrace", capture_stack_trace, 1),
    );
    link(&base, &vm.error_proto, "Error");
    vm.set_global("Error", base.clone());
    for &(name, native) in CLASSES {
        let constructor = super::native_ctor_fn(name, native);
        let mut proto = JsObject::new();
        proto.prototype = Some(vm.error_proto.clone());
        let proto = Rc::new(RefCell::new(proto));
        link(&constructor, &proto, name);
        if let JsValue::Function(function) = &constructor {
            function.borrow_mut().object_proto = Some(base.clone());
        }
        vm.error_classes.push((name, proto));
        vm.set_global(name, constructor);
    }
}

fn prototype(vm: &Vm, class: &str) -> Rc<RefCell<JsObject>> {
    vm.error_classes.iter().find(|(name, _)| *name == class)
        .map_or_else(|| vm.error_proto.clone(), |(_, proto)| proto.clone())
}

/// An error raised by the engine itself.
pub(super) fn make(vm: &Vm, class: &str, message: &str) -> JsValue {
    let mut error = JsObject::new();
    error.prototype = Some(prototype(vm, class));
    error.set_hidden("stack".into(), JsValue::String(vm.make_stack_trace(class, message).into()));
    error.set_hidden("message".into(), JsValue::String(message.into()));
    JsValue::Object(Rc::new(RefCell::new(error)))
}

/// `new RangeError(message, options)`, the same without `new`, and `super()`
/// in a derived class.
fn construct(vm: &mut Vm, args: &[JsValue], class: &str) -> JsValue {
    let aggregate = class == "AggregateError";
    let rest = args.get(aggregate as usize..).unwrap_or(&[]);
    let message = match rest.first() {
        None | Some(JsValue::Undefined) => None,
        Some(message) => match super::native_string::arg_to_text_checked(vm, message) {
            Some(message) => Some(message),
            None => return JsValue::Undefined,
        },
    };
    let proto = prototype(vm, class);
    // Only a new object of this class or of a derived one is still empty.
    let error = match &vm.current_this {
        JsValue::Object(this) if this.borrow().properties.is_empty() && descends(this, &proto) => this.clone(),
        _ => {
            let mut error = JsObject::new();
            error.prototype = Some(proto);
            Rc::new(RefCell::new(error))
        }
    };
    let result = JsValue::Object(error.clone());
    let name = vm.get_property_with_proto(&result, "name");
    let name = if let JsValue::String(name) = name { String::from(name) } else { String::from(class) };
    let stack = vm.make_stack_trace(&name, message.as_ref().map_or("", |text| text.as_str()));
    error.borrow_mut().set_hidden("stack".into(), JsValue::String(stack.into()));
    if let Some(message) = message {
        error.borrow_mut().set_hidden("message".into(), JsValue::String(message));
    }
    if let Some(options @ JsValue::Object(_)) = rest.get(1) {
        if vm.has_property(options, "cause") == Some(true) {
            let cause = vm.get_property_invoking_getter(options, "cause");
            error.borrow_mut().set_hidden("cause".into(), cause);
        }
    }
    if aggregate {
        let list = super::native_map::collect_iterable_entries(vm, args.first().unwrap_or(&JsValue::Undefined));
        error.borrow_mut().set_hidden("errors".into(), JsValue::new_array(list));
    }
    result
}

/// The class of an error object, as far as storing it keeps the class.
pub(super) fn class_of(vm: &Vm, error: &JsObject) -> Option<&'static str> {
    let mut current = error.prototype.clone();
    while let Some(proto) = current {
        if Rc::ptr_eq(&proto, &vm.error_proto) {
            return Some("Error");
        }
        if let Some((name, _)) = vm.error_classes.iter().find(|(_, class)| Rc::ptr_eq(class, &proto)) {
            return Some(name);
        }
        current = proto.borrow().prototype.clone();
    }
    None
}

fn descends(object: &Rc<RefCell<JsObject>>, ancestor: &Rc<RefCell<JsObject>>) -> bool {
    let mut current = object.borrow().prototype.clone();
    while let Some(proto) = current {
        if Rc::ptr_eq(&proto, ancestor) {
            return true;
        }
        current = proto.borrow().prototype.clone();
    }
    false
}

/// `Error.captureStackTrace(object)` gives any object a `stack`.
pub(super) fn capture_stack_trace(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(target) = args.first().filter(|target| target.is_object() || target.is_function()) else {
        vm.throw_native(vm.make_type_error("Error.captureStackTrace needs an object"));
        return JsValue::Undefined;
    };
    let text = |value: JsValue, missing: &str| match value {
        JsValue::String(text) => String::from(text),
        _ => String::from(missing),
    };
    let name = text(vm.get_property_with_proto(target, "name"), "Error");
    let message = text(vm.get_property_with_proto(target, "message"), "");
    let stack = vm.make_stack_trace(&name, &message);
    target.set_hidden_property(String::from("stack"), JsValue::String(stack.into()));
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// Error.prototype.toString
// ═══════════════════════════════════════════════════════════

/// `Error.prototype.toString` (ECMAScript, 20.5.3.4).
pub fn error_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if !this.is_object() && !this.is_function() {
        vm.throw_native(vm.make_type_error("Error.prototype.toString requires that 'this' be a JSReceiver"));
        return JsValue::Undefined;
    }
    let mut parts = [String::from("Error"), String::new()];
    for (part, key) in parts.iter_mut().zip(["name", "message"]) {
        let value = vm.get_property_invoking_getter(&this, key);
        if value.is_undefined() {
            continue;
        }
        match super::native_string::arg_to_text_checked(vm, &value) {
            Some(text) => *part = text.into(),
            None => return JsValue::Undefined,
        }
    }
    let [name, message] = parts;
    JsValue::String(match (name.is_empty(), message.is_empty()) {
        (true, _) => message.into(),
        (_, true) => name.into(),
        _ => alloc::format!("{name}: {message}").into(),
    })
}
