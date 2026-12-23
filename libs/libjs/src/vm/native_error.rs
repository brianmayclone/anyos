//! Error constructor and Error.prototype.toString.

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use super::Vm;
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Error constructor
// ═══════════════════════════════════════════════════════════

/// `new Error(message)` or `Error(message)` — creates an error object.
///
/// When called as `super(msg)` from a derived class constructor, `vm.current_this`
/// is already the derived instance; we set `message`/`name` on it and return it.
/// For a plain `new Error(msg)`, we set up the pre-created `new_obj` (which is
/// `vm.current_this`) and return it so `new_object` uses it.
pub fn ctor_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let message = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    // ES2022: second argument can be { cause: value }
    let cause = args.get(1).and_then(|opts| {
        if let JsValue::Object(obj) = opts {
            let c = obj.borrow().get("cause");
            if c.is_undefined() {
                None
            } else {
                Some(c)
            }
        } else {
            None
        }
    });

    // Build a minimal stack trace string (V8-style).
    let stack_str = {
        let mut s = alloc::format!("Error: {}", message);
        for frame in vm.frames.iter().rev().take(8) {
            let fname = frame.chunk.name.as_ref().map_or("<anonymous>", |n| n.as_str());
            s.push_str("\n    at ");
            s.push_str(fname);
        }
        s
    };

    if let JsValue::Object(obj_rc) = &vm.current_this.clone() {
        let mut o = obj_rc.borrow_mut();
        o.set_hidden(String::from("message"), JsValue::String(message.into()));
        o.set_hidden(String::from("stack"), JsValue::String(stack_str.into()));
        if let Some(cause_val) = cause {
            o.set_hidden(String::from("cause"), cause_val);
        }
        if o.prototype.is_none() {
            o.prototype = Some(vm.error_proto.clone());
        }
        drop(o);
        return vm.current_this.clone();
    }
    let mut obj = JsObject::new();
    obj.prototype = Some(vm.error_proto.clone());
    obj.set_hidden(String::from("message"), JsValue::String(message.into()));
    obj.set_hidden(String::from("stack"), JsValue::String(stack_str.into()));
    if let Some(cause_val) = cause {
        obj.set_hidden(String::from("cause"), cause_val);
    }
    JsValue::Object(Rc::new(RefCell::new(obj)))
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
    let mut stack = text(vm.get_property_with_proto(target, "name"), "Error");
    let message = text(vm.get_property_with_proto(target, "message"), "");
    if !message.is_empty() {
        stack.push_str(": ");
        stack.push_str(&message);
    }
    for frame in vm.frames.iter().rev().take(8) {
        stack.push_str("\n    at ");
        stack.push_str(frame.chunk.name.as_ref().map_or("<anonymous>", |name| name.as_str()));
    }
    target.set_hidden_property(String::from("stack"), JsValue::String(stack.into()));
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// Error.prototype.toString
// ═══════════════════════════════════════════════════════════

// Helper: create a typed error
fn ctor_error_with_name(vm: &mut Vm, args: &[JsValue], type_name: &str) -> JsValue {
    let message = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    let cause = args.get(1).and_then(|opts| {
        if let JsValue::Object(obj) = opts {
            let c = obj.borrow().get("cause");
            if c.is_undefined() {
                None
            } else {
                Some(c)
            }
        } else {
            None
        }
    });

    let stack_str = {
        let mut s = alloc::format!("{}: {}", type_name, message);
        for frame in vm.frames.iter().rev().take(8) {
            let fname = frame.chunk.name.as_ref().map_or("<anonymous>", |n| n.as_str());
            s.push_str("\n    at ");
            s.push_str(fname);
        }
        s
    };

    let ctor = vm.globals.borrow().get(type_name);
    if let JsValue::Object(obj_rc) = &vm.current_this.clone() {
        let mut o = obj_rc.borrow_mut();
        o.set_hidden(String::from("message"), JsValue::String(message.into()));
        o.set_hidden(
            String::from("name"),
            JsValue::String(String::from(type_name).into()),
        );
        o.set_hidden(String::from("stack"), JsValue::String(stack_str.into()));
        if let Some(cause_val) = cause {
            o.set_hidden(String::from("cause"), cause_val);
        }
        if o.prototype.is_none() {
            o.prototype = Some(vm.error_proto.clone());
        }
        if !matches!(ctor, JsValue::Undefined) {
            o.set_hidden(String::from("constructor"), ctor);
        }
        drop(o);
        return vm.current_this.clone();
    }
    let mut obj = JsObject::new();
    obj.prototype = Some(vm.error_proto.clone());
    obj.set_hidden(String::from("message"), JsValue::String(message.into()));
    obj.set(
        String::from("name"),
        JsValue::String(String::from(type_name).into()),
    );
    obj.set_hidden(String::from("stack"), JsValue::String(stack_str.into()));
    if let Some(cause_val) = cause {
        obj.set_hidden(String::from("cause"), cause_val);
    }
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

pub fn ctor_type_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    ctor_error_with_name(vm, args, "TypeError")
}
pub fn ctor_range_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    ctor_error_with_name(vm, args, "RangeError")
}
pub fn ctor_reference_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    ctor_error_with_name(vm, args, "ReferenceError")
}
pub fn ctor_syntax_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    ctor_error_with_name(vm, args, "SyntaxError")
}
pub fn ctor_uri_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    ctor_error_with_name(vm, args, "URIError")
}
pub fn ctor_eval_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    ctor_error_with_name(vm, args, "EvalError")
}

/// `new AggregateError(errors, message)` — creates an error with an `errors` array.
pub fn ctor_aggregate_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let errors = args.first().cloned().unwrap_or(JsValue::Undefined);
    let message = args.get(1).map(|v| v.to_js_string()).unwrap_or_default();

    let errors_arr = match &errors {
        JsValue::Array(_) => errors.clone(),
        _ => JsValue::new_array(alloc::vec::Vec::new()),
    };

    if let JsValue::Object(obj_rc) = &vm.current_this.clone() {
        let mut o = obj_rc.borrow_mut();
        o.set_hidden(String::from("message"), JsValue::String(message.into()));
        o.set(
            String::from("name"),
            JsValue::String(String::from("AggregateError").into()),
        );
        o.set(String::from("errors"), errors_arr);
        if o.prototype.is_none() {
            o.prototype = Some(vm.error_proto.clone());
        }
        drop(o);
        return vm.current_this.clone();
    }
    let mut obj = JsObject::new();
    obj.prototype = Some(vm.error_proto.clone());
    obj.set_hidden(String::from("message"), JsValue::String(message.into()));
    obj.set(
        String::from("name"),
        JsValue::String(String::from("AggregateError").into()),
    );
    obj.set(String::from("errors"), errors_arr);
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

pub fn error_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    match &vm.current_this {
        JsValue::Object(obj) => {
            let o = obj.borrow();
            let name = match o.properties.get("name") {
                Some(p) => p.value.to_js_string(),
                None => String::from("Error"),
            };
            let message = match o.properties.get("message") {
                Some(p) => p.value.to_js_string(),
                None => String::new(),
            };
            if message.is_empty() {
                JsValue::String(name.into())
            } else {
                let mut s = name;
                s.push_str(": ");
                s.push_str(&message);
                JsValue::String(s.into())
            }
        }
        _ => JsValue::String(String::from("Error").into()),
    }
}
