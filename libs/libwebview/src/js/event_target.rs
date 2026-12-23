//! Listener storage and delivery for non-DOM targets, including XHR and
//! MessagePort. No DOM node identities or propagation paths are involved.
use super::arg_string;
use alloc::{vec, vec::Vec};
use libjs::{value::JsObject, vm::native_fn, JsValue, Vm};

pub(super) fn install(proto: &mut JsObject) {
    proto.set(
        "addEventListener".into(),
        native_fn("addEventListener", local_add_event_listener),
    );
    proto.set(
        "removeEventListener".into(),
        native_fn("removeEventListener", local_remove_event_listener),
    );
    proto.set(
        "dispatchEvent".into(),
        native_fn("dispatchEvent", local_dispatch_event),
    );
}

fn local_add_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = arg_string(vm, args, 0);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    if event.is_empty() || !callback.is_function() {
        return JsValue::Undefined;
    }

    let key = alloc::format!("__listeners_{}", event);
    let listeners = vm.current_this.get_property(&key);
    match listeners {
        JsValue::Array(arr) => {
            if !arr
                .borrow()
                .to_dense_vec()
                .iter()
                .any(|entry| entry.strict_eq(&callback))
            {
                arr.borrow_mut().push(callback);
            }
        }
        _ => {
            let arr = JsValue::new_array(vec![callback]);
            vm.current_this.set_hidden_property(key, arr);
        }
    }
    JsValue::Undefined
}

fn local_remove_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = arg_string(vm, args, 0);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    if event.is_empty() || !callback.is_function() {
        return JsValue::Undefined;
    }

    let key = alloc::format!("__listeners_{}", event);
    if let JsValue::Array(arr) = vm.current_this.get_property(&key) {
        let dense = {
            let borrowed = arr.borrow();
            borrowed.to_dense_vec()
        };
        let kept: Vec<JsValue> = dense
            .into_iter()
            .filter(|entry| !entry.strict_eq(&callback))
            .collect();
        vm.current_this
            .set_hidden_property(key, JsValue::new_array(kept));
    }
    JsValue::Undefined
}

fn local_dispatch_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(event) = args.first() else {
        vm.throw_native(vm.make_type_error("dispatchEvent requires an event"));
        return JsValue::Undefined;
    };
    let name = event.get_property("type").to_js_string();
    dispatch_event(vm, &name, event.clone());
    JsValue::Bool(!event.get_property("defaultPrevented").to_boolean())
}

pub(super) fn dispatch_event(vm: &mut Vm, event: &str, evt: JsValue) {
    let this = vm.current_this.clone();
    evt.set_property("target".into(), this.clone());
    evt.set_property("currentTarget".into(), this.clone());

    let prop_name = alloc::format!("on{}", event);
    let cb = vm.get_property_invoking_getter(&this, &prop_name);
    if cb.is_function() {
        let _ = vm.call_value(&cb, &[evt.clone()], this.clone());
        vm.last_exception.take();
    }

    let key = alloc::format!("__listeners_{}", event);
    if let JsValue::Array(arr) = vm.current_this.get_property(&key) {
        let snapshot = arr.borrow().to_dense_vec();
        for listener in snapshot {
            if listener.is_function() {
                let _ = vm.call_value(&listener, &[evt.clone()], this.clone());
                vm.last_exception.take();
            }
        }
    }
}
