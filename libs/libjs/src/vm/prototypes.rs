//! Circles in prototype chains (ECMAScript, 10.1.2.1).

use alloc::rc::Rc;

use super::{native_array, native_object, native_proxy, Vm};
use crate::value::JsValue;

impl Vm {
    /// Whether `target` would inherit from itself with `proto` as its
    /// prototype. A chain may lead through objects, functions and lists. It
    /// ends at a proxy, whose prototype is only known when it is asked for.
    /// An own property named `__proto__` can already have closed a circle
    /// beside `target`. Nothing may be added to such a chain either.
    pub(super) fn prototype_closes_circle(&self, target: &JsValue, proto: &JsValue) -> bool {
        let mut link = proto.clone();
        // A link that moves ahead in ever longer steps meets every circle.
        let (mut mark, mut steps, mut until) = (JsValue::Undefined, 0usize, 1usize);
        loop {
            if native_object::same_value(&link, target) || native_object::same_value(&link, &mark) {
                return true;
            }
            steps += 1;
            if steps == until {
                (mark, until) = (link.clone(), until * 2);
            }
            link = match &link {
                JsValue::Object(object) => {
                    if native_proxy::is_proxy(&link) || Rc::ptr_eq(object, &self.object_proto) {
                        return false;
                    }
                    native_object::object_prototype_value(self, &object.borrow())
                }
                JsValue::Array(list) => native_array::array_effective_proto_value(self, &list.borrow()),
                JsValue::Function(function) => match &function.borrow().object_proto {
                    Some(proto) => proto.clone(),
                    None => JsValue::Object(self.function_proto.clone()),
                },
                _ => return false,
            };
        }
    }
}
