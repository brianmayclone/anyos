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
        (matches!(right, JsValue::Function(_)) && !native_proxy::is_proxy(left)).then(|| self.instance_of(left, right))
    }
}
