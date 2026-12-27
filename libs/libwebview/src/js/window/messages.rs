//! `MessageEvent` and messages of a window to itself.
//! https://html.spec.whatwg.org/multipage/web-messaging.html

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use core::cell::RefCell;

use libjs::value::{JsObject, Property};
use libjs::vm::accessor_fn;
use libjs::{JsValue, Vm};

use super::super::element::live_frame::same_origin;
use super::super::{build_event_object, get_bridge, push_pending_timer, EventData, PendingTimer, TimerKind};
use super::{illegal_constructor, make_native_constructor, native_fn, opt_str, win_event};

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
        JsValue::Array(list) => list.borrow().values_vec().into_iter().filter(is_message_port).collect(),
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

// MessageChannel. Schedulers post to a port to run work in the next task, so
// a message becomes a timer without delay.

pub(super) fn install_channel(vm: &Vm, obj: &mut JsObject, parent: Option<Rc<RefCell<JsObject>>>) {
    let port_ctor = make_native_constructor(
        vm,
        "MessagePort",
        illegal_constructor,
        parent,
    );
    if let JsValue::Object(proto) = vm.get_property_with_proto(&port_ctor, "prototype") {
        let mut proto = proto.borrow_mut();
        super::super::event_target::install(&mut proto);
        proto.set(
            "postMessage".into(),
            native_fn("postMessage", port_post_message),
        );
        proto.set("start".into(), native_fn("start", port_start));
        proto.set("close".into(), native_fn("close", port_close));
        proto.properties.insert(
            "onmessage".into(),
            Property::accessor(
                Some(native_fn("get onmessage", |vm, _| {
                    vm.current_this.get_property("__handler")
                })),
                Some(native_fn("set onmessage", |vm, args| {
                    let callback = args
                        .first()
                        .filter(|v| v.is_function())
                        .cloned()
                        .unwrap_or(JsValue::Null);
                    vm.current_this
                        .set_hidden_property("__handler".into(), callback.clone());
                    if callback.is_function() {
                        port_start(vm, &[]);
                    }
                    JsValue::Undefined
                })),
            ),
        );
    }
    obj.set("MessagePort".into(), port_ctor);
    obj.set(
        "MessageChannel".into(),
        make_native_constructor(vm, "MessageChannel", win_message_channel, None),
    );
}

fn win_message_channel(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("MessageChannel requires new"));
        return JsValue::Undefined;
    }
    if let Some([port1, port2]) = pair(vm) {
        vm.current_this.set_property("port1".into(), port1);
        vm.current_this.set_property("port2".into(), port2);
    }
    JsValue::Undefined
}

/// Two ports that belong together.
pub(in crate::js) fn pair(vm: &mut Vm) -> Option<[JsValue; 2]> {
    let ctor = vm.get_global("MessagePort");
    let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") else {
        return None;
    };
    let make_port = || {
        let mut port = JsObject::with_tag("MessagePort");
        port.prototype = Some(proto.clone());
        let port = JsValue::Object(Rc::new(RefCell::new(port)));
        port.set_hidden_property("__handler".into(), JsValue::Null);
        port.set_hidden_property("__pending".into(), JsValue::new_array(Vec::new()));
        port.set_hidden_property("__deliver".into(), native_fn("deliver", port_deliver));
        port
    };
    let port1 = make_port();
    let port2 = make_port();
    port1.set_hidden_property("__peer".into(), port2.clone());
    port2.set_hidden_property("__peer".into(), port1.clone());
    Some([port1, port2])
}

fn port_start(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let port = vm.current_this.clone();
    start(vm, &port);
    JsValue::Undefined
}

/// Deliver what waits at a port and all that comes later.
pub(in crate::js) fn start(vm: &mut Vm, port: &JsValue) {
    if let JsValue::Array(queue) = port.get_property("__pending") {
        port.set_hidden_property("__pending".into(), JsValue::Null);
        for message in queue.borrow().elements.values() {
            schedule_message(vm, port, message.clone());
        }
    }
}

fn port_close(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let port = vm.current_this.clone();
    let peer = port.get_property("__peer");
    peer.set_hidden_property("__peer".into(), JsValue::Null);
    port.set_hidden_property("__peer".into(), JsValue::Null);
    port.set_hidden_property("__pending".into(), JsValue::Null);
    port.set_hidden_property("__closed".into(), JsValue::Bool(true));
    JsValue::Undefined
}

fn port_post_message(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let port = vm.current_this.clone();
    if port.get_property("__peer").is_nullish() {
        return JsValue::Undefined;
    }
    let data = args.first().cloned().unwrap_or(JsValue::Undefined);
    let data = cloned(vm, data);
    if vm.pending_exception.is_none() {
        post(vm, &port, data);
    }
    JsValue::Undefined
}

/// Send `data` through `port` to the other end of its channel.
pub(in crate::js) fn post(vm: &mut Vm, port: &JsValue, data: JsValue) {
    let peer = port.get_property("__peer");
    if peer.is_nullish() {
        return;
    }
    if let JsValue::Array(queue) = peer.get_property("__pending") {
        if queue.borrow().len() < super::super::MAX_PENDING_TIMERS {
            queue.borrow_mut().push(data);
        }
    } else {
        schedule_message(vm, &peer, data);
    }
}

pub(in crate::js) fn is_message_port(value: &JsValue) -> bool {
    matches!(value, JsValue::Object(object) if object.borrow().internal_tag.as_deref() == Some("MessagePort"))
}

fn schedule_message(vm: &mut Vm, port: &JsValue, data: JsValue) {
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback: port.get_property("__deliver"),
                this_arg: port.clone(),
                args: alloc::vec![data],
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
    }
}

fn port_deliver(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if vm.current_this.get_property("__closed").to_boolean() {
        return JsValue::Undefined;
    }
    let data = args.first().cloned().unwrap_or(JsValue::Undefined);
    let event = event(vm, vm.current_this.clone(), data);
    super::super::event_target::dispatch_event(vm, "message", event);
    JsValue::Undefined
}
