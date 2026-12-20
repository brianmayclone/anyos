//! Document-owned cancellation signals. No JS references cross to network workers.
use super::{event_instance, get_bridge, illegal_constructor, make_native_constructor};
use crate::js::{self, element, xhr_async};
use alloc::{rc::Rc, vec};
use core::cell::RefCell;
use libjs::{
    value::{JsObject, Property},
    vm::native_fn,
    JsValue, Vm,
};

pub(super) fn install(vm: &Vm, window: &mut JsObject, parent: Option<Rc<RefCell<JsObject>>>) {
    let ctor = make_native_constructor(vm, "AbortSignal", illegal_constructor, parent);
    if let JsValue::Function(f) = &ctor {
        if let Some(proto) = f.borrow().prototype.clone() {
            window.set_hidden(
                "__nativeAbortSignalPrototype".into(),
                JsValue::Object(proto.clone()),
            );
            let mut proto = proto.borrow_mut();
            proto.set(
                "throwIfAborted".into(),
                native_fn("throwIfAborted", |vm, _| {
                    if vm.current_this.get_property("aborted").to_boolean() {
                        vm.throw_native(vm.current_this.get_property("reason"));
                    }
                    JsValue::Undefined
                }),
            );
            proto.properties.insert(
                "onabort".into(),
                Property::accessor(
                    Some(native_fn("get onabort", |vm, _| {
                        vm.current_this.get_property("__handler")
                    })),
                    Some(native_fn("set onabort", set_handler)),
                ),
            );
        }
    }
    ctor.set_property(
        "abort".into(),
        native_fn("abort", |vm, args| signal(vm, Some(reason(vm, args)))),
    );
    ctor.set_property("timeout".into(), native_fn("timeout", timeout));
    ctor.set_property("any".into(), native_fn("any", any));
    window.set("AbortSignal".into(), ctor);
    window.set(
        "AbortController".into(),
        make_native_constructor(vm, "AbortController", controller, None),
    );
}

fn readonly(target: &JsValue, key: &str, value: JsValue) {
    if let JsValue::Object(o) = target {
        o.borrow_mut()
            .properties
            .insert(key.into(), Property::readonly(value));
    }
}

fn signal(vm: &mut Vm, reason: Option<JsValue>) -> JsValue {
    let sig = event_instance(vm, "AbortSignal");
    sig.set_hidden_property("__eventTargetListeners".into(), JsValue::new_object());
    sig.set_hidden_property("__handler".into(), JsValue::Null);
    readonly(&sig, "aborted", JsValue::Bool(reason.is_some()));
    readonly(&sig, "reason", reason.unwrap_or(JsValue::Undefined));
    sig
}

fn exception(vm: &Vm, name: &str, message: &str) -> JsValue {
    let err = vm.make_error(message);
    err.set_property("name".into(), JsValue::String(name.into()));
    err
}

fn reason(vm: &Vm, args: &[JsValue]) -> JsValue {
    args.first()
        .filter(|v| !v.is_undefined())
        .cloned()
        .unwrap_or_else(|| exception(vm, "AbortError", "The operation was aborted"))
}

// Keep the event-handler slot in registration order across replacements.
fn set_handler(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sig = vm.current_this.clone();
    let handler = args
        .first()
        .filter(|v| v.is_function())
        .cloned()
        .unwrap_or(JsValue::Null);
    let was_set = sig.get_property("__handler").is_function();
    if was_set != handler.is_function() {
        let table = sig.get_property("__eventTargetListeners");
        let mut listeners = match table.get_property("abort") {
            JsValue::Array(a) => a.borrow().values_vec(),
            _ => vec![],
        };
        if was_set {
            let slot = sig.get_property("__handlerSlot");
            listeners.retain(|v| !v.strict_eq(&slot));
        } else {
            let slot = native_fn("onabort", |vm, args| {
                let target = vm.current_this.clone();
                vm.call_value(&target.get_property("__handler"), args, target)
            });
            sig.set_hidden_property("__handlerSlot".into(), slot.clone());
            listeners.push(slot);
        }
        table.set_property("abort".into(), JsValue::new_array(listeners));
    }
    sig.set_hidden_property("__handler".into(), handler);
    JsValue::Undefined
}

fn abort(vm: &mut Vm, sig: JsValue, reason: JsValue) {
    if sig.get_property("aborted").to_boolean() {
        return;
    }
    readonly(&sig, "aborted", JsValue::Bool(true));
    readonly(&sig, "reason", reason.clone());
    xhr_async::abort_fetches(vm, &sig, &reason);
    let event =
        js::build_event_object(vm, "abort", &js::EventData::None, sig.clone(), false, false);
    let previous = core::mem::replace(&mut vm.current_this, sig);
    element::el_dispatch_event(vm, &[event]);
    vm.current_this = previous;
}

fn controller(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("AbortController requires new"));
        return JsValue::Undefined;
    }
    let ctrl = vm.current_this.clone();
    if let JsValue::Object(o) = &ctrl {
        o.borrow_mut().internal_tag = Some("AbortController".into());
    }
    readonly(&ctrl, "signal", signal(vm, None));
    ctrl.set_property("abort".into(), native_fn("abort", |vm, args| {
        if !matches!(&vm.current_this, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("AbortController")) {
            vm.throw_native(vm.make_type_error("AbortController.abort called on invalid receiver"));
            return JsValue::Undefined;
        }
        abort(vm, vm.current_this.get_property("signal"), reason(vm, args));
        JsValue::Undefined
    }));
    ctrl
}

fn timeout(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let delay = args.first().map_or(f64::NAN, JsValue::to_number);
    if !(0.0..18446744073709551616.0).contains(&delay) {
        vm.throw_native(vm.make_type_error("Invalid timeout"));
        return JsValue::Undefined;
    }
    let sig = signal(vm, None);
    let delay_ms = delay as u64;
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        js::push_pending_timer(
            &mut bridge.timers,
            js::PendingTimer {
                id,
                callback: native_fn("timeout", |vm, _| {
                    abort(
                        vm,
                        vm.current_this.clone(),
                        exception(vm, "TimeoutError", "The operation timed out"),
                    );
                    JsValue::Undefined
                }),
                this_arg: sig.clone(),
                args: vec![],
                delay_ms,
                repeat: false,
                elapsed_ms: 0,
                is_raf: false,
            },
        );
    }
    sig
}

fn any(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(JsValue::Array(arr)) = args.first() {
        for source in arr.borrow().elements.values() {
            if source.get_property("aborted").to_boolean() {
                return signal(vm, Some(source.get_property("reason")));
            }
        }
    }
    signal(vm, None)
}
