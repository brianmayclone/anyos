//! Operators on operands that need no conversion by script. The interpreter
//! and machine code share them.

use super::{is_symbol_value, native_proxy, Vm};
use crate::units;
use crate::value::JsValue;

fn is_primitive(value: &JsValue) -> bool {
    !matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) | JsValue::Empty) && !is_symbol_value(value)
}

/// Whether `+` makes a text of these without running script.
pub(crate) fn can_join(a: &JsValue, b: &JsValue) -> bool {
    (matches!(a, JsValue::String(_)) || matches!(b, JsValue::String(_))) && is_primitive(a) && is_primitive(b)
}

/// `a + b` for operands that `can_join` accepts.
pub(crate) fn join(a: JsValue, b: JsValue) -> JsValue {
    match (a, b) {
        (JsValue::String(mut text), JsValue::String(tail)) => {
            units::append(text.make_mut(), &tail);
            JsValue::String(text)
        }
        (JsValue::String(mut text), tail) => {
            text.make_mut().push_str(&tail.to_js_string());
            JsValue::String(text)
        }
        (head, tail) => {
            let mut text = head.to_js_string();
            text.push_str(&tail.to_js_string());
            JsValue::String(text.into())
        }
    }
}

/// `+value` for a number or a text.
pub(crate) fn plain_number(value: &JsValue) -> Option<f64> {
    match value {
        JsValue::Number(number) => Some(*number),
        JsValue::String(_) if !is_symbol_value(value) => Some(value.to_number()),
        _ => None,
    }
}

impl Vm {
    /// `left instanceof right`, unless that runs script or fails.
    pub(crate) fn plain_instance_of(&mut self, left: &JsValue, right: &JsValue) -> Option<bool> {
        let plain = matches!(right, JsValue::Function(_)) && !native_proxy::is_proxy(left) && !self.may_decide_instances(right);
        plain.then(|| self.instance_of(left, right))
    }

    /// Whether `right` or a class above it could have its own
    /// `Symbol.hasInstance`. Nearly always one missed lookup.
    fn may_decide_instances(&self, right: &JsValue) -> bool {
        let JsValue::Function(function) = right else { return right.is_object() };
        let function = function.borrow();
        function.object_proto.is_some() || function.own_props.get(super::native_symbol::WELL_KNOWN_HAS_INSTANCE).is_some()
    }

    /// The method that answers `instanceof` for `right` (ES2023, 13.10.2),
    /// unless it is the one of all functions.
    pub(crate) fn instance_decider(&mut self, right: &JsValue) -> Option<JsValue> {
        if !self.may_decide_instances(right) {
            return None;
        }
        let method = self.get_property_invoking_getter(right, super::native_symbol::WELL_KNOWN_HAS_INSTANCE);
        let standard = matches!(&method, JsValue::Function(method)
            if matches!(method.borrow().kind, crate::value::FnKind::Native(native) if native as usize == super::native_function::has_instance as usize));
        (method.is_function() && !standard).then_some(method)
    }
}
