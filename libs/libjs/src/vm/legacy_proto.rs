//! Assignment to `__proto__` (ECMAScript, 20.1.3.8).

use super::{native_object, native_proxy, Vm};
use crate::value::JsValue;

impl Vm {
    /// Make `proto` the prototype of an object, function or list. Other
    /// values on either side leave everything as it is.
    pub(super) fn assign_prototype(&mut self, target: &JsValue, proto: &JsValue) -> Result<(), JsValue> {
        if !matches!(proto, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) | JsValue::Null) {
            return Ok(());
        }
        match (target, proto) {
            // The trap of a proxy may refuse or throw.
            _ if native_proxy::is_proxy(target) => {
                native_proxy::proxy_set_prototype_of(self, target, proto);
            }
            (JsValue::Object(object), JsValue::Object(_) | JsValue::Null) => {
                let proto = if let JsValue::Object(proto) = proto { Some(proto.clone()) } else { None };
                if !native_object::set_prototype_of_internal(self, object, proto) {
                    return Err(self.make_type_error("Cannot set prototype"));
                }
            }
            (JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_), _) => {
                native_object::object_set_prototype_of(self, &[target.clone(), proto.clone()]);
            }
            _ => {}
        }
        self.pending_exception.take().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use crate::JsEngine;

    #[test]
    fn functions_and_lists_take_a_prototype_too() {
        for key in [".__proto__", "['__pro' + 'to__']"] {
            for (script, expected) in [
                // How Knockout makes its observables.
                ("const base = {extend() { return this() }}, fn = {}; fn@ = base;
                  function make(v) { function f() { return v } f@ = fn; return f } return make(7).extend()", "7"),
                ("const f = () => 1; f@ = {x: 2}; return [f.x, f(), typeof f.call].join()", "2,1,undefined"),
                ("function p() {} p.q = 3; function f() {} f@ = p; return [f.q, typeof f.call].join()", "3,function"),
                ("const l = [1, 2]; l@ = {last() { return this[1] }}; return [l.last(), typeof l.map].join()", "2,undefined"),
                ("const l = [1]; l@ = 5; return l.map(x => x + 1).join()", "2"),
                ("function a() {} function b() {} a@ = b; try { b@ = a } catch (e) { return e.name }", "TypeError"),
                ("const o = {}; o@ = [4]; return o[0]", "4"),
                ("Object.prototype@ = null; try { Object.prototype@ = {} } catch (e) { return e.name }", "TypeError"),
                ("const o = new Proxy({}, {setPrototypeOf() { throw new RangeError }}); try { o@ = {} } catch (e) { return e.name }",
                 "RangeError"),
            ] {
                let script = alloc::format!("(() => {{ {script} }})()").replace('@', key);
                assert_eq!(JsEngine::new().eval(&script).to_js_string(), expected, "{script}");
            }
        }
    }
}
