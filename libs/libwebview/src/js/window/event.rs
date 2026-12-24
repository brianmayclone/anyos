//! The `Event` interface: what every event inherits.

use libjs::value::{JsObject, Property};
use libjs::{JsValue, Vm};

use super::native_fn;

/// Methods and constants all events share.
/// https://dom.spec.whatwg.org/#interface-event
pub(super) fn install(proto: &mut JsObject) {
    let methods: [(&str, fn(&mut Vm, &[JsValue]) -> JsValue); 4] = [
        ("preventDefault", super::super::native_prevent_default),
        ("stopPropagation", super::super::native_stop_propagation),
        ("stopImmediatePropagation", super::super::native_stop_immediate_propagation),
        ("composedPath", super::super::element::composed_path),
    ];
    for (name, method) in methods {
        proto.set(name.into(), native_fn(name, method));
    }
    let interface = proto.properties.get("constructor").map(|property| property.value.clone());
    for (value, name) in ["NONE", "CAPTURING_PHASE", "AT_TARGET", "BUBBLING_PHASE"].iter().enumerate() {
        let constant = || Property::readonly(JsValue::Number(value as f64));
        proto.properties.insert((*name).into(), constant());
        if let Some(JsValue::Function(interface)) = &interface {
            interface.borrow_mut().own_props.insert((*name).into(), JsValue::Number(value as f64));
        }
    }
}
