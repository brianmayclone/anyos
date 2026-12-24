//! `MessageEvent` and messages of a window to itself.
//! https://html.spec.whatwg.org/multipage/web-messaging.html

use alloc::string::String;
use alloc::vec::Vec;

use libjs::value::{JsObject, Property};
use libjs::vm::accessor_fn;
use libjs::{JsValue, Vm};

use super::super::element::live_frame::same_origin;
use super::super::{build_event_object, get_bridge, push_pending_timer, EventData, PendingTimer, TimerKind};
use super::{native_fn, opt_str, win_event};

/// Attributes of a `MessageEvent`. Each value lies in a slot of the event.
const FIELDS: &[(&str, fn(&mut Vm, &[JsValue]) -> JsValue)] = &[
    ("data", |vm, _| vm.current_this.get_property("\0data")),
    ("origin", |vm, _| vm.current_this.get_property("\0origin")),
    ("lastEventId", |vm, _| vm.current_this.get_property("\0lastEventId")),
    ("source", |vm, _| vm.current_this.get_property("\0source")),
    ("ports", |vm, _| vm.current_this.get_property("\0ports")),
];

pub(in crate::js) fn set_field(event: &JsValue, name: &str, value: JsValue) {
    event.set_hidden_property(alloc::format!("\0{name}"), value);
}

pub(super) fn install(proto: &mut JsObject) {
    for (name, get) in FIELDS {
        proto.properties.insert((*name).into(), Property::accessor(Some(accessor_fn(name, false, *get)), None));
    }
}

/// `new MessageEvent(type, init)`.
pub(super) fn constructor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = win_event(vm, args);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    for key in ["data", "source"] {
        let value = options.get_property(key);
        set_field(&event, key, if value.is_undefined() { JsValue::Null } else { value });
    }
    for key in ["origin", "lastEventId"] {
        set_field(&event, key, opt_str(options.get_property(key), ""));
    }
    let ports = options.get_property("ports");
    let ports = match ports {
        JsValue::Array(a) => a.borrow().values_vec(),
        _ => Vec::new(),
    };
    set_field(&event, "ports", JsValue::new_array(ports));
    event
}

/// A message the browser itself delivers to `target`.
pub(in crate::js) fn event(vm: &mut Vm, target: JsValue, data: JsValue) -> JsValue {
    let event = build_event_object(vm, "message", &EventData::None, target, false, false);
    event.set_property("composed".into(), JsValue::Bool(false));
    set_field(&event, "data", data);
    set_field(&event, "origin", JsValue::String(String::new().into()));
    set_field(&event, "lastEventId", JsValue::String(String::new().into()));
    set_field(&event, "source", JsValue::Null);
    set_field(&event, "ports", JsValue::new_array(Vec::new()));
    event
}

/// What a receiver gets of `data`. Leaves an exception if it cannot be sent.
pub(super) fn cloned(vm: &mut Vm, data: JsValue) -> JsValue {
    if matches!(data, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        libjs::vm::native_es2024::structured_clone(vm, &[data])
    } else {
        data
    }
}

/// `postMessage(message, targetOrigin, transfer)` or `postMessage(message, options)`.
/// The message arrives in a task of its own.
pub(super) fn post_to_self(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let argument = |at: usize| args.get(at).cloned().unwrap_or(JsValue::Undefined);
    let (target, transfer) = match argument(1) {
        JsValue::Object(options) => {
            let options = JsValue::Object(options);
            (options.get_property("targetOrigin"), options.get_property("transfer"))
        }
        target => (target, argument(2)),
    };
    let target = if target.is_nullish() { String::from("/") } else { target.to_js_string() };
    let address = vm.get_global("location").get_property("href").to_js_string();
    if target != "*" && target != "/" {
        if super::super::http::serialized_origin(&target).is_none() {
            let error = vm.make_error("Invalid target origin");
            error.set_property("name".into(), JsValue::String("SyntaxError".into()));
            vm.throw_native(error);
            return JsValue::Undefined;
        }
        if !same_origin(&target, &address) {
            return JsValue::Undefined;
        }
    }
    let data = cloned(vm, argument(0));
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let ports: Vec<JsValue> = match transfer {
        JsValue::Array(list) => list.borrow().values_vec().into_iter().filter(super::is_message_port).collect(),
        _ => Vec::new(),
    };
    let window = vm.get_global("window");
    let message = event(vm, window.clone(), data);
    set_field(&message, "origin", vm.get_global("location").get_property("origin"));
    set_field(&message, "source", window.clone());
    set_field(&message, "ports", JsValue::new_array(ports));
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        push_pending_timer(&mut bridge.timers, PendingTimer {
            id,
            callback: native_fn("message", |vm, args| {
                deliver(vm, &args[0]);
                JsValue::Undefined
            }),
            this_arg: window,
            args: alloc::vec![message],
            delay_ms: 0,
            repeat: false,
            elapsed_ms: 0,
            kind: TimerKind::Ordinary,
        });
    }
    JsValue::Undefined
}

/// Call the listeners of the window for a message.
pub(in crate::js) fn deliver(vm: &mut Vm, message: &JsValue) {
    let window = vm.get_global("window");
    let callbacks = super::super::element::synthetic_event_callbacks(vm, usize::MAX, "message", None);
    let handler = vm.get_property_invoking_getter(&window, "onmessage");
    if !callbacks.iter().any(|listener| listener.callback.strict_eq(&handler)) {
        super::super::call_event_listener(vm, &handler, message, &window);
    }
    for listener in callbacks {
        listener.invoke(vm, message, &window);
    }
}
