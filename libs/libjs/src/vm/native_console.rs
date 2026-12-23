//! console.log / console.warn / console.error

use alloc::string::String;

use super::Vm;
use crate::value::*;

const MAX_CONSOLE_OUTPUT: usize = 128;

// ═══════════════════════════════════════════════════════════
// console methods
// ═══════════════════════════════════════════════════════════

pub fn console_log(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let msg = format_args_to_string(args);
    push_console_output(vm, msg);
    JsValue::Undefined
}

pub fn console_warn(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut msg = String::from("[WARN] ");
    msg.push_str(&format_args_to_string(args));
    push_console_output(vm, msg);
    JsValue::Undefined
}

pub fn console_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut msg = String::from("[ERROR] ");
    msg.push_str(&format_args_to_string(args));
    // Add call stack for debugging
    let mut stack = String::from(" [at: ");
    for (fi, frame) in vm.frames.iter().rev().take(6).enumerate() {
        let fname = frame.chunk.name.as_ref().map_or("(anon)", |n| n.as_str());
        if fi > 0 {
            stack.push_str(" <- ");
        }
        stack.push_str(fname);
    }
    stack.push(']');
    msg.push_str(&stack);
    push_console_output(vm, msg);
    JsValue::Undefined
}

pub fn console_assert(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.first().map(|v| v.to_boolean()).unwrap_or(false) {
        return JsValue::Undefined;
    }

    let mut msg = String::from("[ASSERT] ");
    if args.len() > 1 {
        msg.push_str(&format_args_to_string(&args[1..]));
    } else {
        msg.push_str("Assertion failed");
    }
    push_console_output(vm, msg);
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// Helper
// ═══════════════════════════════════════════════════════════

fn push_console_output(vm: &mut Vm, msg: String) {
    if vm.console_output.len() >= MAX_CONSOLE_OUTPUT {
        let overflow = vm.console_output.len() + 1 - MAX_CONSOLE_OUTPUT;
        vm.console_output.drain(0..overflow);
    }
    vm.console_output.push(msg);
}

/// An error with what caused it, as browsers print it.
fn append_error(out: &mut String, value: &JsValue) {
    let mut value = value.clone();
    for depth in 0..5 {
        let JsValue::Object(object) = &value else {
            out.push_str(&format_args_to_string(&[value]));
            return;
        };
        let object = object.borrow();
        let text = |name| match object.get(name) {
            JsValue::String(text) if !text.is_empty() => Some(text),
            _ => None,
        };
        let (name, message) = (text("name"), text("message"));
        if name.is_none() && message.is_none() {
            out.push_str("[object Object]");
            return;
        }
        let mut title = String::from(name.as_ref().map_or("Error", |name| name.as_str()));
        if let Some(message) = message {
            title.push_str(": ");
            title.push_str(&message);
        }
        // The stack of an error usually begins with this line.
        let stack = text("stack").map(|stack| String::from(stack.as_str())).unwrap_or_default();
        if !stack.starts_with(&title) {
            out.push_str(&title);
            if !stack.is_empty() {
                out.push(' ');
            }
        }
        out.push_str(&stack);
        let cause = match object.get("cause") {
            JsValue::Undefined => return,
            // Frameworks put details of the origin next to the error.
            JsValue::Array(list) => list.borrow().iter_entries().next().map(|(_, first)| first.clone()),
            cause => Some(cause),
        };
        let Some(cause) = cause.filter(|_| depth < 4) else { return };
        out.push_str(" Caused by: ");
        drop(object);
        value = cause;
    }
}

fn format_args_to_string(args: &[JsValue]) -> String {
    let mut out = String::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        match arg {
            JsValue::Empty => out.push_str("<empty>"),
            JsValue::String(s) => out.push_str(s),
            JsValue::Undefined => out.push_str("undefined"),
            JsValue::Null => out.push_str("null"),
            JsValue::Bool(true) => out.push_str("true"),
            JsValue::Bool(false) => out.push_str("false"),
            JsValue::Number(n) => out.push_str(&format_number(*n)),
            JsValue::Array(a) => {
                let arr = a.borrow();
                out.push('[');
                let mut first = true;
                for (_, el) in arr.iter_entries() {
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    out.push_str(&el.to_js_string());
                }
                out.push(']');
            }
            JsValue::Object(_) => append_error(&mut out, arg),
            JsValue::Function(f) => {
                let func = f.borrow();
                out.push_str("[Function");
                if let Some(ref name) = func.name {
                    out.push_str(": ");
                    out.push_str(name);
                }
                out.push(']');
            }
            JsValue::BigInt(bi) => {
                out.push_str(&bi.to_string_radix(10));
                out.push('n');
            }
        }
    }
    out
}
